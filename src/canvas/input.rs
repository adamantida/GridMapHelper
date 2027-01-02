//! Ввод полотна: мировые координаты, hit-test, выделение, перетаскивание, ресайз,
//! панорама, зум, инструменты `V/H/P/R/T`, черновик пути, рамка выделения,
//! подтверждения удаления и горячие клавиши.
//!
//! Модуль не зависит от `TextureCache` и окна: чистая точка входа
//! [`handle_canvas_input`] принимает нормализованный снимок кадра [`CanvasInput`],
//! а [`handle_canvas_input_egui`] читает `egui::InputState` и измеренные подписи
//! (`layout_canvas_labels`). Изменяемое состояние, не входящее в `AtlasTab`
//! (черновик пути, рамка, призрак точки, наведение, контекстное меню, ожидающее
//! подтверждения удаление, захват указателя), живёт в [`CanvasState`]; `App`
//! (Task 11) хранит его рядом с активной вкладкой.
//!
//! Все изменения проекта выполняются общими действиями `app::actions`, поэтому
//! история, каскады и отмена работают так же, как из инспектора. Файловые
//! намерения (`Ctrl+S`, `Ctrl+O`, «Добавить изображение») возвращаются флагами
//! [`InputOutcome`] — диалоги открывает `App`.

use std::collections::HashMap;

use egui::{Context, Event, Key, PointerButton, Pos2, Rect, Vec2};

use crate::app::actions;
use crate::app::state::{
    BlockRef, DragKind, InlineTarget, PathTemplate, SelectModifiers, Selection, Toast, Tool,
    default_path_templates, group_of_block,
};
use crate::app::tab::AtlasTab;
use crate::geometry::base::Rect as WorldRect;
use crate::geometry::hit_test::{
    HitTarget, RESIZE_HANDLE_RADIUS, hit_test_anchor_with_hidden,
    hit_test_with_labels_note_heights_and_hidden,
};
use crate::geometry::labels::PathLabel;
use crate::geometry::{
    DEFAULT_ZOOM, layout_path_labels, location_card_rect, location_image_rect, note_height,
    note_rect, note_width, wheel_zoom_factor,
};
use crate::model::{
    AnchorId, LocationId, NoteAttachment, NoteId, PathId, Project, effective_group_locked,
    effective_location_hidden, effective_location_locked, effective_note_hidden,
    effective_note_locked, effective_path_hidden, effective_path_locked,
};

use super::context_menu::{
    ContextMenuState, MenuKeyAction, apply_context_command, context_menu_for,
    context_target_for_click_with_metrics, menu_key_action, selection_group_id,
};
use super::render::{CanvasOverlay, DraftPath};

pub use super::confirm::show_delete_confirmation;

// ----------------------------------------------------------------------
// Константы ввода
// ----------------------------------------------------------------------

/// Порог движения указателя в экранных px, после которого drag/рамка считаются начатыми.
pub const DRAG_THRESHOLD_PX: f32 = 3.0;
/// Отступ новых точек привязки от края изображения (как в макете: `0.025..0.975`).
pub const ANCHOR_UV_MARGIN: f32 = 0.025;
/// Множитель кнопок «+»/«−» масштаба (как в макете: 1.15).
pub const ZOOM_BUTTON_FACTOR: f32 = 1.15;

// ----------------------------------------------------------------------
// Нормализованный ввод кадра
// ----------------------------------------------------------------------

/// Нажатие клавиши с модификаторами.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CanvasKey {
    /// Логическая клавиша egui.
    pub key: Key,
    /// Командный модификатор (`Ctrl` на Windows/Linux, `Cmd` на macOS).
    pub ctrl: bool,
    /// `Shift`.
    pub shift: bool,
    /// `Alt`.
    pub alt: bool,
}

impl CanvasKey {
    /// Клавиша без модификаторов.
    #[must_use]
    pub const fn plain(key: Key) -> Self {
        Self {
            key,
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    /// Клавиша с командным модификатором (`Ctrl`/`Cmd`).
    #[must_use]
    pub const fn ctrl(key: Key) -> Self {
        Self {
            key,
            ctrl: true,
            shift: false,
            alt: false,
        }
    }

    /// Клавиша с `Ctrl` и `Shift`.
    #[must_use]
    pub const fn ctrl_shift(key: Key) -> Self {
        Self {
            key,
            ctrl: true,
            shift: true,
            alt: false,
        }
    }

    /// Клавиша с `Shift`.
    #[must_use]
    pub const fn shift(key: Key) -> Self {
        Self {
            key,
            ctrl: false,
            shift: true,
            alt: false,
        }
    }

    /// Клавиша с `Alt`.
    #[must_use]
    pub const fn alt(key: Key) -> Self {
        Self {
            key,
            ctrl: false,
            shift: false,
            alt: true,
        }
    }
}

/// Нормализованный снимок ввода за один кадр (экранные координаты окна egui).
///
/// Для тестов без окна есть конструкторы [`CanvasInput::click`],
/// [`CanvasInput::press`], [`CanvasInput::drag`], [`CanvasInput::release`] и др.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CanvasInput {
    /// Указатель в абсолютных экранных координатах.
    pub pointer: Option<Pos2>,
    /// Левая кнопка нажата в этом кадре.
    pub primary_pressed: bool,
    /// Левая кнопка отпущена в этом кадре.
    pub primary_released: bool,
    /// Левая кнопка удерживается.
    pub primary_down: bool,
    /// Правая кнопка нажата в этом кадре.
    pub secondary_pressed: bool,
    /// Средняя кнопка нажата в этом кадре.
    pub middle_pressed: bool,
    /// Средняя кнопка отпущена в этом кадре.
    pub middle_released: bool,
    /// Средняя кнопка удерживается.
    pub middle_down: bool,
    /// Двойной клик левой кнопкой в этом кадре (egui сообщает его на отпускании).
    pub primary_double_clicked: bool,
    /// Прокрутка колеса по вертикали за кадр (положительная — вверх, к увеличению масштаба).
    pub scroll_delta_y: f32,
    /// Модификаторы клика (`Shift`/`Ctrl`/`Alt`).
    pub modifiers: SelectModifiers,
    /// Удерживается ли `Space` (панорама).
    pub space_down: bool,
    /// Нажатия клавиш за кадр (без повторов).
    pub keys: Vec<CanvasKey>,
    /// Фокус в текстовом поле/виджете: горячие клавиши полотна не срабатывают.
    pub keyboard_captured: bool,
}

impl CanvasInput {
    /// Наведение указателя без нажатий.
    #[must_use]
    pub fn hover(pointer: Pos2) -> Self {
        Self {
            pointer: Some(pointer),
            ..Self::default()
        }
    }

    /// Нажатие левой кнопки в `pos`.
    #[must_use]
    pub fn press(pos: Pos2, modifiers: SelectModifiers) -> Self {
        Self {
            pointer: Some(pos),
            primary_pressed: true,
            primary_down: true,
            modifiers,
            ..Self::default()
        }
    }

    /// Перемещение с удерживаемой левой кнопкой.
    #[must_use]
    pub fn drag(pos: Pos2, modifiers: SelectModifiers) -> Self {
        Self {
            pointer: Some(pos),
            primary_down: true,
            modifiers,
            ..Self::default()
        }
    }

    /// Отпускание левой кнопки в `pos`.
    #[must_use]
    pub fn release(pos: Pos2, modifiers: SelectModifiers) -> Self {
        Self {
            pointer: Some(pos),
            primary_released: true,
            modifiers,
            ..Self::default()
        }
    }

    /// Одиночный клик левой кнопкой за один кадр (нажатие и отпускание).
    #[must_use]
    pub fn click(pos: Pos2, modifiers: SelectModifiers) -> Self {
        Self {
            pointer: Some(pos),
            primary_pressed: true,
            primary_released: true,
            modifiers,
            ..Self::default()
        }
    }

    /// Клик правой кнопкой в `pos`.
    #[must_use]
    pub fn secondary_click(pos: Pos2, modifiers: SelectModifiers) -> Self {
        Self {
            pointer: Some(pos),
            secondary_pressed: true,
            modifiers,
            ..Self::default()
        }
    }

    /// Двойной клик левой кнопкой за один кадр.
    #[must_use]
    pub fn double_click(pos: Pos2, modifiers: SelectModifiers) -> Self {
        Self {
            pointer: Some(pos),
            primary_pressed: true,
            primary_released: true,
            primary_double_clicked: true,
            modifiers,
            ..Self::default()
        }
    }

    /// Нажатие клавиши без модификаторов.
    #[must_use]
    pub fn key(key: Key) -> Self {
        Self {
            keys: vec![CanvasKey::plain(key)],
            ..Self::default()
        }
    }

    /// Нажатие клавиши с модификаторами.
    #[must_use]
    pub fn key_with(key: CanvasKey) -> Self {
        Self {
            keys: vec![key],
            ..Self::default()
        }
    }

    /// Колесо мыши в `pos` с вертикальной дельтой `delta_y`.
    #[must_use]
    pub fn wheel(pos: Pos2, delta_y: f32) -> Self {
        Self {
            pointer: Some(pos),
            scroll_delta_y: delta_y,
            ..Self::default()
        }
    }

    /// Нажатие средней кнопки в `pos` (панорама).
    #[must_use]
    pub fn middle_press(pos: Pos2) -> Self {
        Self {
            pointer: Some(pos),
            middle_pressed: true,
            middle_down: true,
            ..Self::default()
        }
    }

    /// Перемещение с удерживаемой средней кнопкой.
    #[must_use]
    pub fn middle_drag(pos: Pos2) -> Self {
        Self {
            pointer: Some(pos),
            middle_down: true,
            ..Self::default()
        }
    }

    /// Отпускание средней кнопки в `pos`.
    #[must_use]
    pub fn middle_release(pos: Pos2) -> Self {
        Self {
            pointer: Some(pos),
            middle_released: true,
            ..Self::default()
        }
    }

    /// Помечает, что удерживается `Space` (панорама `Space`+drag).
    #[must_use]
    pub fn with_space(mut self) -> Self {
        self.space_down = true;
        self
    }

    /// Строит снимок из `egui::InputState`.
    ///
    /// `pointer_allowed = false` отбрасывает указатель, кнопки и колесо (указатель
    /// над плавающим UI полотна), но сохраняет клавиши.
    #[must_use]
    pub fn from_input_state(input: &egui::InputState, pointer_allowed: bool) -> Self {
        let pointer = if pointer_allowed {
            input
                .pointer
                .latest_pos()
                .or_else(|| input.pointer.interact_pos())
        } else {
            None
        };
        let modifiers = SelectModifiers {
            shift: input.modifiers.shift,
            ctrl: input.modifiers.command || input.modifiers.ctrl,
            alt: input.modifiers.alt,
        };
        let mut keys = Vec::new();
        for event in &input.events {
            if let Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = event
            {
                keys.push(CanvasKey {
                    key: *key,
                    ctrl: modifiers.command || modifiers.ctrl,
                    shift: modifiers.shift,
                    alt: modifiers.alt,
                });
            }
        }
        Self {
            pointer,
            primary_pressed: pointer_allowed && input.pointer.primary_pressed(),
            primary_released: pointer_allowed && input.pointer.primary_released(),
            primary_down: pointer_allowed && input.pointer.primary_down(),
            secondary_pressed: pointer_allowed && input.pointer.secondary_pressed(),
            middle_pressed: pointer_allowed && input.pointer.button_pressed(PointerButton::Middle),
            middle_released: pointer_allowed
                && input.pointer.button_released(PointerButton::Middle),
            middle_down: pointer_allowed && input.pointer.middle_down(),
            primary_double_clicked: pointer_allowed
                && input.pointer.button_double_clicked(PointerButton::Primary),
            scroll_delta_y: if pointer_allowed {
                input.smooth_scroll_delta.y
            } else {
                0.0
            },
            modifiers,
            space_down: input.key_down(Key::Space),
            keys,
            keyboard_captured: false,
        }
    }
}

/// Результат обработки ввода за кадр: флаги перерисовки и намерения для `App`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InputOutcome {
    /// Проект или состояние ввода изменились — нужна перерисовка.
    pub repaint: bool,
    /// Запрошено окно сохранения (`Ctrl+S`); файловую операцию выполняет `App`.
    pub save_requested: bool,
    /// Запрошен диалог открытия файла (`Ctrl+O`).
    pub open_requested: bool,
    /// Запрошен выбор изображения («Добавить изображение»).
    pub add_image_requested: bool,
    /// Нужно показать инспектор («Открыть свойства», «Переименовать» группу).
    pub reveal_inspector: bool,
    /// Запрошено копирование выделения (`Ctrl+C`); выполняет `App`.
    pub copy_requested: bool,
    /// Запрошена вставка из внутреннего буфера (`Ctrl+V`); выполняет `App`.
    pub paste_requested: bool,
    /// Запрошено дублирование выделения (`Ctrl+D`); выполняет `App`.
    pub duplicate_requested: bool,
    /// Запрошено открытие палитры поиска (`Ctrl+F`); выполняет `App`.
    pub search_requested: bool,
    /// Тост для показа пользователю.
    pub toast: Option<Toast>,
}

impl InputOutcome {
    /// Объединяет флаги и намерения другого результата в этот.
    pub fn merge(&mut self, other: InputOutcome) {
        self.repaint |= other.repaint;
        self.save_requested |= other.save_requested;
        self.open_requested |= other.open_requested;
        self.add_image_requested |= other.add_image_requested;
        self.reveal_inspector |= other.reveal_inspector;
        self.copy_requested |= other.copy_requested;
        self.paste_requested |= other.paste_requested;
        self.duplicate_requested |= other.duplicate_requested;
        self.search_requested |= other.search_requested;
        if other.toast.is_some() {
            self.toast = other.toast;
        }
    }
}

// ----------------------------------------------------------------------
// Состояние взаимодействия полотна
// ----------------------------------------------------------------------

/// Призрак точки привязки под курсором в инструменте `Tool::Point`.
#[derive(Debug, Clone, PartialEq)]
pub struct AnchorGhost {
    /// Локация, на изображение которой ставится точка.
    pub location_id: LocationId,
    /// Привязка к изображению с учётом отступа [`ANCHOR_UV_MARGIN`].
    pub u: f32,
    /// Вертикальная привязка к изображению с учётом отступа [`ANCHOR_UV_MARGIN`].
    pub v: f32,
    /// Мировая позиция призрака (снап к изображению).
    pub world: [f32; 2],
}

/// Наведение указателя на объекты полотна (переносится в `CanvasOverlay`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CanvasHover {
    /// Локация под курсором.
    pub location: Option<LocationId>,
    /// Заметка под курсором.
    pub note: Option<NoteId>,
    /// Путь под курсором.
    pub path: Option<PathId>,
    /// Точка привязки под курсором (или цель черновика пути).
    pub anchor: Option<AnchorId>,
    /// Ручка ресайза под курсором.
    pub resize_handle: Option<LocationId>,
    /// Ручка ресайза заметки под курсором.
    pub note_resize_handle: Option<NoteId>,
    /// Ручка размера выбранного якоря под курсором.
    pub anchor_resize_handle: Option<AnchorId>,
    /// Waypoint-маркер под курсором: `(путь, индекс)`.
    pub waypoint: Option<(PathId, usize)>,
}

/// Захват указателя канвасом на время перетаскивания.
#[derive(Debug, Clone, PartialEq)]
pub enum PointerCapture {
    /// Панорамирование; `primary` — начато левой кнопкой (иначе средней).
    Pan {
        /// Последняя экранная позиция указателя.
        last_screen: Pos2,
        /// Начато левой кнопкой (`Space+drag`, рука, пустое полотно) или средней.
        primary: bool,
    },
    /// Перетаскивание выделения, ресайз или waypoint.
    Drag {
        /// Мировая точка pointer down.
        origin_world: [f32; 2],
        /// Экранная точка pointer down (порог движения).
        origin_screen: Pos2,
        /// Порог движения пройден, `update_drag` уже вызывался.
        started: bool,
    },
    /// Рамка выделения (`Shift`+drag по пустому полотну).
    Marquee {
        /// Мировая точка начала рамки.
        origin_world: [f32; 2],
        /// Экранная точка начала рамки (порог движения).
        origin_screen: Pos2,
        /// Добавлять ли блоки к текущему выделению (`Ctrl`+`Shift`+рамка).
        additive: bool,
    },
}

/// Что будет удалено после подтверждения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteAction {
    /// Локация со всеми точками и связанными путями.
    Location(LocationId),
    /// Точка привязки и связанные с ней пути.
    Anchor(AnchorId),
    /// Участники группы или множественного выделения.
    Blocks(Vec<BlockRef>),
}

/// Запрос подтверждения удаления (каскад, группа или множество блоков).
///
/// `App`/модалка показывает поля `title`, `message`, `confirm_label`, `cancel_label`;
/// подтверждение выполняет [`confirm_pending_delete`], отмену — [`cancel_pending_delete`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingDelete {
    /// Заголовок диалога.
    pub title: String,
    /// Текст подтверждения.
    pub message: String,
    /// Подпись кнопки подтверждения.
    pub confirm_label: String,
    /// Подпись кнопки отмены.
    pub cancel_label: String,
    /// Действие после подтверждения.
    pub action: DeleteAction,
}

/// Состояние взаимодействия с полотном, не входящее в `AtlasTab`.
#[derive(Debug, Clone)]
pub struct CanvasState {
    /// Черновик пути (инструмент `R`): от якоря к курсору или наведённому якорю.
    pub draft: Option<DraftPath>,
    /// Призрак точки привязки (инструмент `P`).
    pub ghost: Option<AnchorGhost>,
    /// Наведение указателя на объекты.
    pub hover: CanvasHover,
    /// Прямоугольник рамки выделения в мировых координатах.
    pub marquee: Option<WorldRect>,
    /// Открытое контекстное меню.
    pub context_menu: Option<ContextMenuState>,
    /// Ожидающее подтверждения удаление.
    pub pending_delete: Option<PendingDelete>,
    /// `pending_delete` создан в этом кадре обработчиком ввода меню: первый вызов
    /// `show_delete_confirmation` только снимает флаг и не подтверждает диалог тем же
    /// `Enter`/`Space`, что активировал пункт меню. Для прямых `request_delete_*` — `false`.
    pub pending_delete_fresh: bool,
    /// Активный захват указателя (панорама, перетаскивание, рамка).
    pub capture: Option<PointerCapture>,
    /// Удерживается ли `Space` для панорамы.
    pub space_down: bool,
    /// Показывать ли ручку ресайза заметки (актуальное состояние инструмента из
    /// ввода; `None` — не переопределять флаг `CanvasOverlay::apply_selection`).
    pub show_note_resize_handles: Option<bool>,
    /// Шаблоны путей (runtime-зеркало настроек приложения).
    pub path_templates: [PathTemplate; 3],
    /// Индекс выбранного шаблона пути.
    pub selected_path_template: usize,
    /// Показывать скрытые объекты полупрозрачно.
    pub show_hidden: bool,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            draft: None,
            ghost: None,
            hover: CanvasHover::default(),
            marquee: None,
            context_menu: None,
            pending_delete: None,
            pending_delete_fresh: false,
            capture: None,
            space_down: false,
            show_note_resize_handles: None,
            path_templates: default_path_templates(),
            selected_path_template: 0,
            show_hidden: false,
        }
    }
}

impl CanvasState {
    /// Новое пустое состояние взаимодействия.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Активный шаблон пути (индекс защищён от выхода за границы).
    #[must_use]
    pub fn active_path_template(&self) -> &PathTemplate {
        let index = self
            .selected_path_template
            .min(self.path_templates.len().saturating_sub(1));
        &self.path_templates[index]
    }

    /// Сбрасывает черновик пути, призрак, рамку и наведение (например, при смене инструмента).
    pub fn clear_tool_transients(&mut self) {
        self.draft = None;
        self.ghost = None;
        self.marquee = None;
        self.hover = CanvasHover::default();
        if matches!(self.capture, Some(PointerCapture::Marquee { .. })) {
            self.capture = None;
        }
    }

    /// Переносит наведение, черновик и рамку в `CanvasOverlay` для `render_canvas`.
    ///
    /// Выделение заполняется отдельно через `CanvasOverlay::apply_selection`;
    /// `show_resize_handles` рекомендуется выставлять как
    /// `tab.tool == Tool::Select && matches!(tab.selection, Selection::Location(_))`.
    pub fn apply_to_overlay(&self, overlay: &mut CanvasOverlay) {
        overlay.hover_location = self.hover.location.clone();
        overlay.hover_note = self.hover.note.clone();
        overlay.hover_path = self.hover.path.clone();
        overlay.hover_anchor = self.hover.anchor.clone();
        overlay.hover_resize_handle = self.hover.resize_handle.clone();
        overlay.hover_note_resize_handle = self.hover.note_resize_handle.clone();
        overlay.hover_anchor_resize_handle = self.hover.anchor_resize_handle.clone();
        overlay.hover_waypoint = self.hover.waypoint.clone();
        overlay.draft = self.draft.clone();
        overlay.marquee = self.marquee;
        if let Some(show) = self.show_note_resize_handles {
            overlay.show_note_resize_handles = show;
        }
    }
}

// ----------------------------------------------------------------------
// Чтение egui::InputState и чистые точки входа
// ----------------------------------------------------------------------

/// Читает нормализованный ввод кадра из `egui::Context`.
///
/// Указатель, кнопки и колесо отбрасываются вне прямоугольника полотна
/// `viewport`, а также над плавающим egui-UI (панель инструментов, контекстное
/// меню, inline-редактор, инспектор, модалки, окно калькулятора), кроме случая
/// активного захвата канваса. Принадлежность указателя полотну определяется по
/// его положению и слою egui: полотно живёт на фоновом слое, а плавающие
/// элементы — на Foreground/Middle/Tooltip. `is_pointer_over_egui` для этого не
/// подходит: внутри `App::ui` он считает фоном весь root UI и блокирует ввод.
/// Клавиши отбрасываются, если фокус в текстовом поле/виджете
/// (`egui_wants_keyboard_input`) или открыт inline-редактор.
#[must_use]
pub fn read_canvas_input(
    ctx: &Context,
    viewport: Rect,
    tab: &AtlasTab,
    state: &CanvasState,
) -> CanvasInput {
    let keyboard_captured = ctx.egui_wants_keyboard_input() || tab.inline_edit.is_some();
    let pointer_pos = ctx.input(|input| {
        input
            .pointer
            .latest_pos()
            .or_else(|| input.pointer.interact_pos())
    });
    let over_canvas = pointer_pos.is_some_and(|position| {
        viewport.contains(position)
            && ctx
                .layer_id_at(position)
                .is_none_or(|layer| layer.order == egui::Order::Background)
    });
    let pointer_allowed = state.capture.is_some() || over_canvas;
    let mut input = ctx.input(|input| CanvasInput::from_input_state(input, pointer_allowed));
    input.keyboard_captured = keyboard_captured;
    if keyboard_captured {
        input.keys.clear();
        input.space_down = false;
    }
    input
}

/// Обрабатывает ввод полотна с подписями путей по умолчанию (оценка ширин).
///
/// Чистая точка входа для QA и интеграций без окна: `viewport` — область полотна
/// в абсолютных экранных координатах egui; мировые координаты считаются как
/// `camera.screen_to_world(screen - viewport.min)`.
pub fn handle_canvas_input(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    viewport: Rect,
    input: &CanvasInput,
) -> InputOutcome {
    let labels = layout_path_labels(&tab.project);
    handle_canvas_input_with_labels(tab, state, viewport, input, &labels)
}

/// То же, что [`handle_canvas_input`], с готовым списком подписей путей
/// (например, измеренных `layout_canvas_labels(ctx, &project)`).
///
/// Ширины полей названия/времени подписи здесь оцениваются (как в
/// `geometry::layout_path_labels`); для измеренных подписей используйте
/// [`handle_canvas_input_with_measured_labels`] или [`handle_canvas_input_egui`].
pub fn handle_canvas_input_with_labels(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    viewport: Rect,
    input: &CanvasInput,
    labels: &[PathLabel],
) -> InputOutcome {
    handle_canvas_input_internal(
        tab,
        state,
        viewport,
        input,
        labels,
        None,
        NoteInputMetrics::default(),
    )
}

fn measured_part_widths(ctx: &Context, project: &Project) -> super::layout::LabelPartWidths {
    project
        .paths
        .iter()
        .map(|path| (path.id.clone(), super::layout::label_part_widths(ctx, path)))
        .collect()
}

fn measured_note_heights(ctx: &Context, project: &Project) -> HashMap<NoteId, f32> {
    project
        .notes
        .iter()
        .map(|note| {
            (
                note.id.clone(),
                super::layout::note_effective_height_world(ctx, note),
            )
        })
        .collect()
}

/// Измеренная требуемая высота карточки заметки (хром + тело) по тексту и
/// ширине в мировых px; используется для `DragKind::ResizeNote`.
type NoteRequiredHeightMetric<'a> = &'a dyn Fn(&str, f32) -> f32;

/// Измеренные метрики заметок для кадра ввода (в pure-режиме без `Context` —
/// `None`, тогда используются оценки `geometry`).
#[derive(Clone, Copy, Default)]
struct NoteInputMetrics<'a> {
    heights: Option<&'a HashMap<NoteId, f32>>,
    required_height: Option<NoteRequiredHeightMetric<'a>>,
}

/// То же, что [`handle_canvas_input`], с измеренными подписями
/// (`layout_canvas_labels(ctx, &project)`) и измеренными ширинами полей подписи.
///
/// Двойной клик по подписи пути делит её на название/время по тем же измеренным
/// ширинам, что `render_canvas` и [`super::inline_edit::inline_text_rect`].
pub fn handle_canvas_input_with_measured_labels(
    ctx: &Context,
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    viewport: Rect,
    input: &CanvasInput,
) -> InputOutcome {
    let part_widths = measured_part_widths(ctx, &tab.project);
    let note_heights = measured_note_heights(ctx, &tab.project);
    let labels = super::render::layout_canvas_labels_with_note_heights(
        ctx,
        &tab.project,
        &note_heights,
        state.show_hidden,
    );
    let note_metrics = |text: &str, width: f32| {
        super::layout::note_required_height_world_for_text(ctx, text, width)
    };
    handle_canvas_input_internal(
        tab,
        state,
        viewport,
        input,
        &labels,
        Some(&part_widths),
        NoteInputMetrics {
            heights: Some(&note_heights),
            required_height: Some(&note_metrics),
        },
    )
}

fn handle_canvas_input_internal(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    viewport: Rect,
    input: &CanvasInput,
    labels: &[PathLabel],
    part_widths: Option<&super::layout::LabelPartWidths>,
    notes: NoteInputMetrics<'_>,
) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    let note_heights = notes.heights;
    state.show_note_resize_handles =
        Some(tab.tool == Tool::Select && matches!(tab.selection, Selection::Note(_)));
    if tab.inline_edit.is_some() || state.pending_delete.is_some() {
        state.space_down = input.space_down && !input.keyboard_captured;
        return outcome;
    }
    // Открытое меню забирает клавиатуру; указатель меню обрабатывает show_context_menu.
    if state.context_menu.is_some() {
        // Правый клик вне открытого меню сразу открывает новое меню в новой точке.
        let reopen = input.secondary_pressed
            && input.pointer.is_some_and(|position| {
                state
                    .context_menu
                    .as_ref()
                    .and_then(|menu| menu.rect)
                    .is_none_or(|rect| !rect.contains(position))
            });
        if !reopen {
            if !input.keyboard_captured {
                for key in &input.keys {
                    let Some(menu) = state.context_menu.as_mut() else {
                        break;
                    };
                    match menu_key_action(menu, key.key) {
                        MenuKeyAction::MoveHighlight => {
                            outcome.repaint = true;
                        }
                        MenuKeyAction::Activate(command) => {
                            state.context_menu = None;
                            let applied = apply_context_command(tab, state, viewport, command);
                            outcome.merge(applied);
                            outcome.repaint = true;
                            break;
                        }
                        MenuKeyAction::Close => {
                            state.context_menu = None;
                            outcome.repaint = true;
                            break;
                        }
                        MenuKeyAction::Ignore => {}
                    }
                }
            }
            return outcome;
        }
        state.context_menu = None;
    }
    state.space_down = input.space_down && !input.keyboard_captured;
    let pointer_inside = input
        .pointer
        .is_some_and(|position| viewport.contains(position));
    let pointer_world = input.pointer.map(|position| {
        tab.camera
            .screen_to_world([position.x - viewport.min.x, position.y - viewport.min.y])
    });
    let primary_down = input.primary_down || (input.primary_pressed && !input.primary_released);
    let middle_down = input.middle_down || (input.middle_pressed && !input.middle_released);

    // Клавиатура: Esc имеет приоритет; горячие клавиши не работают во время захвата.
    if !input.keyboard_captured {
        let escape = input
            .keys
            .iter()
            .any(|key| key.key == Key::Escape && !key.ctrl && !key.alt);
        if escape {
            outcome.merge(handle_escape(tab, state));
            return outcome;
        }
        if state.capture.is_none() {
            for key in &input.keys {
                outcome.merge(handle_hotkey(tab, state, viewport, *key));
            }
        }
    }

    // Колесо мыши: зум к курсору (без активного захвата указателя).
    if state.capture.is_none()
        && input.scroll_delta_y != 0.0
        && input.scroll_delta_y.is_finite()
        && let Some(position) = input.pointer
        && viewport.contains(position)
        && zoom_camera_at(
            tab,
            viewport,
            position,
            wheel_zoom_factor(input.scroll_delta_y),
        )
    {
        outcome.repaint = true;
    }

    // Наведение, призрак точки и цель черновика пути — когда нет захвата.
    if state.capture.is_none() {
        if pointer_inside && let Some(world) = pointer_world {
            update_hover(tab, state, world, labels, note_heights);
        } else {
            state.hover = CanvasHover::default();
            state.ghost = None;
            if let Some(draft) = &mut state.draft {
                draft.to_anchor = None;
                draft.cursor_world = None;
            }
        }
    }

    // Продолжение активного захвата (панорама, drag, рамка).
    if state.capture.is_some() {
        outcome.merge(advance_capture(
            tab,
            state,
            input,
            pointer_world,
            notes.required_height,
        ));
    }

    // Новое нажатие левой кнопки внутри области полотна.
    if let Some(position) = input.pointer
        && input.primary_pressed
        && state.capture.is_none()
        && viewport.contains(position)
        && let Some(world) = pointer_world
    {
        if state.space_down || tab.tool == Tool::Hand {
            state.capture = Some(PointerCapture::Pan {
                last_screen: position,
                primary: true,
            });
            state.hover = CanvasHover::default();
            state.ghost = None;
        } else {
            match tab.tool {
                Tool::Select => outcome.merge(select_press(
                    tab,
                    state,
                    PressContext {
                        screen: position,
                        world,
                        modifiers: input.modifiers,
                        double_clicked: input.primary_double_clicked,
                        labels,
                        part_widths,
                        note_heights,
                    },
                )),
                Tool::Point => outcome.merge(point_press(tab, state, world, position)),
                Tool::Road => outcome.merge(road_press(tab, state, world)),
                Tool::Note => outcome.merge(note_press(tab, state, world)),
                Tool::Hand => {}
            }
        }
    }

    // Средняя кнопка — панорама в любой момент без захвата.
    if let Some(position) = input.pointer
        && input.middle_pressed
        && state.capture.is_none()
        && viewport.contains(position)
    {
        state.capture = Some(PointerCapture::Pan {
            last_screen: position,
            primary: false,
        });
        state.hover = CanvasHover::default();
        state.ghost = None;
    }

    // Правый клик по полотну: выбор объекта и контекстное меню у курсора.
    if let Some(position) = input.pointer
        && input.secondary_pressed
        && viewport.contains(position)
        && state.capture.is_none()
        && let Some(world) = pointer_world
    {
        let target = context_target_for_click_with_metrics(
            tab,
            world,
            input.modifiers,
            labels,
            note_heights,
            state.show_hidden,
        );
        let model = context_menu_for(&tab.project, &target, &tab.selection);
        state.context_menu = Some(ContextMenuState::open(model, position));
        state.hover = CanvasHover::default();
        state.ghost = None;
        state.marquee = None;
        outcome.repaint = true;
    }

    // Отпускание кнопки: завершение захвата (в том числе в том же кадре, что и нажатие).
    if state.capture.is_some() {
        let release = match state.capture.as_ref() {
            Some(PointerCapture::Pan { .. }) => {
                input.primary_released || input.middle_released || (!primary_down && !middle_down)
            }
            Some(PointerCapture::Drag { .. }) => {
                input.primary_released || !primary_down || tab.drag.is_none()
            }
            Some(PointerCapture::Marquee { .. }) => input.primary_released || !primary_down,
            None => false,
        };
        if release {
            outcome.merge(finish_capture(
                tab,
                state,
                input,
                pointer_world,
                note_heights,
            ));
        }
    }

    // egui сообщает двойной клик на отпускании: если drag не двигал объект — inline-редактор.
    if input.primary_double_clicked
        && input.primary_released
        && state.capture.is_none()
        && state.context_menu.is_none()
        && tab.inline_edit.is_none()
        && tab.tool == Tool::Select
        && let (Some(position), Some(world)) = (input.pointer, pointer_world)
        && viewport.contains(position)
        && !matches!(
            &tab.selection,
            Selection::Note(note_id)
                if hit_note_resize_handle(&tab.project, note_id, world, note_heights).is_some()
        )
    {
        outcome.merge(try_double_click_inline(
            tab,
            state,
            world,
            labels,
            part_widths,
            note_heights,
        ));
    }

    outcome
}

/// Обрабатывает ввод полотна из `egui::Context` с измеренными подписями путей.
///
/// Порядок вызова в кадре `App`: `handle_canvas_input_egui` → `render_canvas` →
/// `show_inline_editor` → `show_context_menu` → `show_tool_rail` →
/// `show_delete_confirmation`.
///
/// Когда открыто контекстное меню, все нажатия клавиш этого кадра потребляются из
/// `ctx.input` после чтения: меню забирает клавиатуру, поэтому тот же `Enter`/`Space`
/// не активирует открывшийся inline-редактор или подтверждение удаления ниже в кадре.
pub fn handle_canvas_input_egui(
    ctx: &Context,
    viewport: Rect,
    tab: &mut AtlasTab,
    state: &mut CanvasState,
) -> InputOutcome {
    state.show_note_resize_handles =
        Some(tab.tool == Tool::Select && matches!(tab.selection, Selection::Note(_)));
    if tab.inline_edit.is_some() || state.pending_delete.is_some() {
        return InputOutcome::default();
    }
    let input = read_canvas_input(ctx, viewport, tab, state);
    let menu_was_open = state.context_menu.is_some();
    if menu_was_open && !input.keyboard_captured {
        ctx.input_mut(|input| {
            input
                .events
                .retain(|event| !matches!(event, Event::Key { pressed: true, .. }));
        });
    }
    let had_pending = state.pending_delete.is_some();
    let had_inline = tab.inline_edit.is_some();
    let note_heights = measured_note_heights(ctx, &tab.project);
    let labels = super::render::layout_canvas_labels_with_note_heights(
        ctx,
        &tab.project,
        &note_heights,
        state.show_hidden,
    );
    let note_metrics = |text: &str, width: f32| {
        super::layout::note_required_height_world_for_text(ctx, text, width)
    };
    let outcome = if menu_was_open {
        handle_canvas_input_internal(
            tab,
            state,
            viewport,
            &input,
            &labels,
            None,
            NoteInputMetrics {
                heights: Some(&note_heights),
                required_height: Some(&note_metrics),
            },
        )
    } else {
        let part_widths = measured_part_widths(ctx, &tab.project);
        handle_canvas_input_internal(
            tab,
            state,
            viewport,
            &input,
            &labels,
            Some(&part_widths),
            NoteInputMetrics {
                heights: Some(&note_heights),
                required_height: Some(&note_metrics),
            },
        )
    };
    if !had_pending && state.pending_delete.is_some() {
        state.pending_delete_fresh = true;
    }
    if !had_inline && let Some(edit) = &tab.inline_edit {
        // Редактор открыт этим кадром (Enter/Space по пункту меню, двойной клик,
        // создание пути/заметки): Enter этого же прохода не должен его коммитить.
        let key = egui::Id::unique(("gridmap_inline_edit_fresh", &edit.target));
        ctx.data_mut(|data| {
            data.insert_temp(key, true);
        });
    }
    if state.hover.resize_handle.is_some()
        || state.hover.note_resize_handle.is_some()
        || state.hover.anchor_resize_handle.is_some()
        || matches!(
            tab.drag.as_ref().map(|session| &session.kind),
            Some(DragKind::ResizeAnchor { .. })
        )
    {
        ctx.set_cursor_icon(egui::CursorIcon::ResizeNwSe);
    } else if matches!(
        tab.drag.as_ref().map(|session| &session.kind),
        Some(DragKind::Anchor { .. })
    ) {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if state.hover.anchor.as_ref().is_some_and(|anchor_id| {
        crate::geometry::find_anchor(&tab.project, anchor_id).is_some_and(|(location, _)| {
            !effective_location_locked(&tab.project, location)
                && !effective_location_hidden(&tab.project, location)
        })
    }) {
        ctx.set_cursor_icon(egui::CursorIcon::Grab);
    }
    outcome
}

// ----------------------------------------------------------------------
// Наведение, призрак точки, черновик пути
// ----------------------------------------------------------------------

fn selection_context(selection: &Selection) -> (Option<LocationId>, Option<PathId>) {
    match selection {
        Selection::Location(id) => (Some(id.clone()), None),
        Selection::Path(id) => (None, Some(id.clone())),
        _ => (None, None),
    }
}

/// Призрак точки привязки под мировой точкой `world` (инструмент `P`).
///
/// Возвращает `None`, если под курсором не изображение локации (плашка, заметка,
/// путь, подпись или якорь перекрывают картинку). `(u, v)` ограничиваются
/// отступом [`ANCHOR_UV_MARGIN`] от краёв изображения.
#[must_use]
pub fn ghost_at(project: &Project, world: [f32; 2], labels: &[PathLabel]) -> Option<AnchorGhost> {
    ghost_at_with_hidden_notes(project, world, labels, false, None)
}

/// То же, что [`ghost_at`], с учётом режима показа скрытых и измеренных высот
/// заметок: призрак ставится только на видимую локацию, которую не перекрывают
/// видимые объекты.
#[must_use]
pub fn ghost_at_with_hidden_notes(
    project: &Project,
    world: [f32; 2],
    labels: &[PathLabel],
    show_hidden: bool,
    note_heights: Option<&HashMap<NoteId, f32>>,
) -> Option<AnchorGhost> {
    let hit = hit_test_with_labels_note_heights_and_hidden(
        project,
        world,
        None,
        None,
        labels,
        note_heights,
        show_hidden,
    );
    let Some(HitTarget::Location { location_id }) = hit else {
        return None;
    };
    let location = project
        .locations
        .iter()
        .find(|location| location.id == location_id)?;
    if effective_location_locked(project, location) || effective_location_hidden(project, location)
    {
        return None;
    }
    let height = location.width / location.aspect;
    if !(location.width.is_finite() && location.width > 0.0 && height.is_finite() && height > 0.0) {
        return None;
    }
    if !location_image_rect(location).contains(world) {
        return None;
    }
    let max_uv = 1.0 - ANCHOR_UV_MARGIN;
    let u = ((world[0] - location.x) / location.width).clamp(ANCHOR_UV_MARGIN, max_uv);
    let v = ((world[1] - location.y) / height).clamp(ANCHOR_UV_MARGIN, max_uv);
    let snapped = [location.x + u * location.width, location.y + v * height];
    Some(AnchorGhost {
        location_id: location.id.clone(),
        u,
        v,
        world: snapped,
    })
}

fn hit_note_resize_handle(
    project: &Project,
    selected_note: &NoteId,
    world: [f32; 2],
    note_heights: Option<&HashMap<NoteId, f32>>,
) -> Option<NoteId> {
    let note = project
        .notes
        .iter()
        .find(|note| &note.id == selected_note)?;
    let height = note_heights
        .and_then(|heights| heights.get(selected_note).copied())
        .unwrap_or_else(|| note_height(note));
    let center = [note.x + note_width(note), note.y + height];
    let distance = (world[0] - center[0]).hypot(world[1] - center[1]);
    if distance <= RESIZE_HANDLE_RADIUS {
        Some(note.id.clone())
    } else {
        None
    }
}

/// Ручка размера выбранного в `V` якоря под мировой точкой `world` (не для
/// locked/hidden локации; только при `Selection::Anchor`).
fn anchor_resize_handle_target(tab: &AtlasTab, world: [f32; 2]) -> Option<(AnchorId, LocationId)> {
    let Selection::Anchor(anchor_id) = &tab.selection else {
        return None;
    };
    let (location, anchor) = crate::geometry::find_anchor(&tab.project, anchor_id)?;
    if effective_location_locked(&tab.project, location)
        || effective_location_hidden(&tab.project, location)
        || actions::anchor_has_locked_attached_note(&tab.project, &anchor.id)
    {
        return None;
    }
    let center = crate::geometry::base::anchor_world_pos(location, anchor);
    let radius_world = super::layout::anchor_marker_radius(anchor);
    if super::layout::anchor_resize_handle_hit(center, radius_world, tab.camera.zoom, world) {
        Some((anchor.id.clone(), location.id.clone()))
    } else {
        None
    }
}

fn update_hover(
    tab: &AtlasTab,
    state: &mut CanvasState,
    world: [f32; 2],
    labels: &[PathLabel],
    note_heights: Option<&HashMap<NoteId, f32>>,
) {
    let show_hidden = state.show_hidden;
    state.hover = CanvasHover::default();
    match tab.tool {
        Tool::Select => {
            if let Some((anchor_id, _)) = anchor_resize_handle_target(tab, world) {
                state.hover.anchor_resize_handle = Some(anchor_id);
                return;
            }
            if let Selection::Note(selected_note) = &tab.selection
                && let Some(note) = tab.project.notes.iter().find(|n| &n.id == selected_note)
                && !effective_note_locked(&tab.project, note)
                && !effective_note_hidden(&tab.project, note)
                && let Some(note_id) =
                    hit_note_resize_handle(&tab.project, selected_note, world, note_heights)
            {
                state.hover.note_resize_handle = Some(note_id);
                return;
            }
            let (selected_location, selected_path) = selection_context(&tab.selection);
            match hit_test_with_labels_note_heights_and_hidden(
                &tab.project,
                world,
                selected_location.as_ref(),
                selected_path.as_ref(),
                labels,
                note_heights,
                show_hidden,
            ) {
                Some(HitTarget::ResizeHandle { location_id }) => {
                    let draggable = tab
                        .project
                        .locations
                        .iter()
                        .find(|location| location.id == location_id)
                        .is_some_and(|location| {
                            !effective_location_locked(&tab.project, location)
                                && !effective_location_hidden(&tab.project, location)
                        });
                    if draggable {
                        state.hover.resize_handle = Some(location_id);
                    }
                }
                Some(HitTarget::Waypoint { path_id, index }) => {
                    let hover = tab
                        .project
                        .paths
                        .iter()
                        .find(|path| path.id == path_id)
                        .is_some_and(|path| {
                            !effective_path_locked(&tab.project, path)
                                && !effective_path_hidden(&tab.project, path)
                        });
                    if hover {
                        state.hover.waypoint = Some((path_id, index));
                    }
                }
                Some(HitTarget::Anchor { anchor_id, .. }) => {
                    state.hover.anchor = Some(anchor_id);
                }
                Some(HitTarget::PathLabel { path_id }) | Some(HitTarget::Path { path_id }) => {
                    state.hover.path = Some(path_id);
                }
                Some(HitTarget::Note { note_id }) => {
                    state.hover.note = Some(note_id);
                }
                Some(HitTarget::Location { location_id }) => {
                    state.hover.location = Some(location_id);
                }
                None => {}
            }
        }
        Tool::Road => {
            if let Some((anchor_id, _)) = hit_test_anchor_with_hidden(&tab.project, world, false) {
                state.hover.anchor = Some(anchor_id);
            }
        }
        Tool::Point => {
            if let Some((anchor_id, _)) =
                hit_test_anchor_with_hidden(&tab.project, world, show_hidden)
            {
                state.hover.anchor = Some(anchor_id);
            }
        }
        Tool::Note | Tool::Hand => {}
    }
    match tab.tool {
        Tool::Point => {
            state.ghost = if state.hover.anchor.is_some() {
                None
            } else {
                ghost_at_with_hidden_notes(&tab.project, world, labels, show_hidden, note_heights)
            };
        }
        Tool::Road => {
            let hovered_anchor = hit_test_anchor_with_hidden(&tab.project, world, false)
                .map(|(anchor_id, _)| anchor_id);
            if let Some(draft) = &mut state.draft {
                let target = hovered_anchor.filter(|anchor_id| anchor_id != &draft.from);
                draft.to_anchor = target;
                draft.cursor_world = if draft.to_anchor.is_some() {
                    None
                } else {
                    Some(world)
                };
            }
        }
        Tool::Select | Tool::Note | Tool::Hand => {}
    }
}

// ----------------------------------------------------------------------
// Нажатия инструментов
// ----------------------------------------------------------------------

fn try_double_click_inline(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    world: [f32; 2],
    labels: &[PathLabel],
    part_widths: Option<&super::layout::LabelPartWidths>,
    note_heights: Option<&HashMap<NoteId, f32>>,
) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    let show_hidden = state.show_hidden;
    let target = match part_widths {
        Some(widths) => {
            super::inline_edit::inline_target_at_world_with_widths_and_note_heights_and_hidden(
                &tab.project,
                world,
                labels,
                widths,
                note_heights,
                show_hidden,
            )
        }
        None => super::inline_edit::inline_target_at_world_with_note_heights_and_hidden(
            &tab.project,
            world,
            labels,
            note_heights,
            show_hidden,
        ),
    };
    let Some(target) = target else {
        return outcome;
    };
    tab.tool = Tool::Select;
    state.clear_tool_transients();
    if actions::begin_inline_edit(tab, target) {
        outcome.repaint = true;
    }
    outcome
}

#[derive(Clone, Copy)]
struct PressContext<'a> {
    screen: Pos2,
    world: [f32; 2],
    modifiers: SelectModifiers,
    double_clicked: bool,
    labels: &'a [PathLabel],
    part_widths: Option<&'a super::layout::LabelPartWidths>,
    note_heights: Option<&'a HashMap<NoteId, f32>>,
}

fn select_press(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    press: PressContext<'_>,
) -> InputOutcome {
    let PressContext {
        screen,
        world,
        modifiers,
        double_clicked,
        labels,
        part_widths,
        note_heights,
    } = press;
    let mut outcome = InputOutcome::default();
    if let Some((anchor_id, location_id)) = anchor_resize_handle_target(tab, world) {
        if actions::begin_drag(
            tab,
            DragKind::ResizeAnchor {
                anchor_id,
                location_id,
            },
        ) {
            state.capture = Some(PointerCapture::Drag {
                origin_world: world,
                origin_screen: screen,
                started: false,
            });
            state.hover = CanvasHover::default();
            outcome.repaint = true;
        }
        return outcome;
    }
    let note_handle = match &tab.selection {
        Selection::Note(selected_note) => {
            let editable = tab
                .project
                .notes
                .iter()
                .find(|note| &note.id == selected_note)
                .is_some_and(|note| {
                    !effective_note_locked(&tab.project, note)
                        && !effective_note_hidden(&tab.project, note)
                });
            if editable {
                hit_note_resize_handle(&tab.project, selected_note, world, note_heights)
            } else {
                None
            }
        }
        _ => None,
    };
    if let Some(note_id) = note_handle {
        let start_height = note_heights
            .and_then(|heights| heights.get(&note_id).copied())
            .or_else(|| {
                tab.project
                    .notes
                    .iter()
                    .find(|note| note.id == note_id)
                    .map(note_height)
            })
            .unwrap_or(0.0);
        if actions::begin_note_resize(tab, &note_id, start_height) {
            state.capture = Some(PointerCapture::Drag {
                origin_world: world,
                origin_screen: screen,
                started: false,
            });
            state.hover = CanvasHover::default();
            outcome.repaint = true;
        }
        return outcome;
    }
    if double_clicked && !modifiers.additive() && !modifiers.alt {
        let inline = try_double_click_inline(tab, state, world, labels, part_widths, note_heights);
        if inline.repaint {
            return inline;
        }
    }
    let (selected_location, selected_path) = selection_context(&tab.selection);
    let hit = hit_test_with_labels_note_heights_and_hidden(
        &tab.project,
        world,
        selected_location.as_ref(),
        selected_path.as_ref(),
        labels,
        note_heights,
        state.show_hidden,
    );
    match hit {
        Some(HitTarget::ResizeHandle { location_id }) => {
            if actions::begin_drag(tab, DragKind::Resize(location_id)) {
                state.capture = Some(PointerCapture::Drag {
                    origin_world: world,
                    origin_screen: screen,
                    started: false,
                });
                state.hover = CanvasHover::default();
                outcome.repaint = true;
            }
        }
        Some(HitTarget::Waypoint { path_id, index }) => {
            if actions::begin_drag(tab, DragKind::Waypoint { path_id, index }) {
                state.capture = Some(PointerCapture::Drag {
                    origin_world: world,
                    origin_screen: screen,
                    started: false,
                });
                state.hover = CanvasHover::default();
                outcome.repaint = true;
            }
        }
        Some(HitTarget::Anchor {
            anchor_id,
            location_id,
        }) => {
            tab.click_anchor(anchor_id.clone());
            if actions::begin_drag(
                tab,
                DragKind::Anchor {
                    anchor_id,
                    location_id,
                },
            ) {
                state.capture = Some(PointerCapture::Drag {
                    origin_world: world,
                    origin_screen: screen,
                    started: false,
                });
                state.hover = CanvasHover::default();
            }
            outcome.repaint = true;
        }
        Some(HitTarget::PathLabel { path_id }) | Some(HitTarget::Path { path_id }) => {
            tab.click_path(path_id);
            outcome.repaint = true;
        }
        Some(HitTarget::Note { note_id }) => {
            outcome.merge(block_press(
                tab,
                state,
                BlockRef::Note(note_id),
                world,
                screen,
                modifiers,
            ));
        }
        Some(HitTarget::Location { location_id }) => {
            outcome.merge(block_press(
                tab,
                state,
                BlockRef::Location(location_id),
                world,
                screen,
                modifiers,
            ));
        }
        None => {
            if modifiers.shift {
                // Shift+drag по пустому полотну — рамка выделения (Ctrl делает её аддитивной).
                state.capture = Some(PointerCapture::Marquee {
                    origin_world: world,
                    origin_screen: screen,
                    additive: modifiers.ctrl,
                });
                state.marquee = None;
                outcome.repaint = true;
            } else {
                if !tab.selection.is_empty() {
                    tab.clear_selection();
                }
                state.capture = Some(PointerCapture::Pan {
                    last_screen: screen,
                    primary: true,
                });
                state.hover = CanvasHover::default();
                outcome.repaint = true;
            }
        }
    }
    outcome
}

fn block_press(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    block: BlockRef,
    world: [f32; 2],
    screen: Pos2,
    modifiers: SelectModifiers,
) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    if modifiers.additive() {
        // Shift/Ctrl+клик по блоку — добавить/убрать блок в множественном выделении.
        tab.click_block(block, modifiers);
        outcome.repaint = true;
        return outcome;
    }
    let keep_multi =
        !modifiers.alt && matches!(&tab.selection, Selection::Multi(set) if set.contains(&block));
    let keep_group = !modifiers.alt
        && matches!(
            &tab.selection,
            Selection::Group(group_id)
                if group_of_block(&tab.project, &block).as_ref() == Some(group_id)
        );
    if !keep_multi && !keep_group {
        tab.click_block(block, modifiers);
    }
    if actions::begin_drag(tab, DragKind::Move) {
        state.capture = Some(PointerCapture::Drag {
            origin_world: world,
            origin_screen: screen,
            started: false,
        });
        state.hover = CanvasHover::default();
    }
    outcome.repaint = true;
    outcome
}

fn point_press(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    world: [f32; 2],
    screen: Pos2,
) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    if let Some((anchor_id, location_id)) =
        hit_test_anchor_with_hidden(&tab.project, world, state.show_hidden)
    {
        tab.click_anchor(anchor_id.clone());
        if actions::begin_drag(
            tab,
            DragKind::Anchor {
                anchor_id,
                location_id,
            },
        ) {
            state.capture = Some(PointerCapture::Drag {
                origin_world: world,
                origin_screen: screen,
                started: false,
            });
            state.hover = CanvasHover::default();
            state.ghost = None;
            outcome.repaint = true;
        }
        return outcome;
    }
    let Some(ghost) = state.ghost.clone() else {
        return outcome;
    };
    match actions::add_anchor(tab, &ghost.location_id, ghost.u, ghost.v) {
        Some(_) => {
            state.ghost = None;
            state.hover = CanvasHover::default();
            outcome.repaint = true;
            outcome.toast = Some(Toast::success("Точка привязана к картинке"));
        }
        None => {
            outcome.toast = Some(Toast::alert("Достигнут лимит точек привязки на локации"));
        }
    }
    outcome
}

fn road_press(tab: &mut AtlasTab, state: &mut CanvasState, world: [f32; 2]) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    // В обычном режиме черновик от скрывшегося якоря сбрасывается: скрытые
    // объекты не должны участвовать в создании пути.
    if !state.show_hidden
        && state.draft.as_ref().is_some_and(|draft| {
            crate::geometry::find_anchor(&tab.project, &draft.from)
                .is_none_or(|(location, _)| effective_location_hidden(&tab.project, location))
        })
    {
        state.draft = None;
        state.hover = CanvasHover::default();
        outcome.repaint = true;
        return outcome;
    }
    // Путь нельзя начать/закончить на скрытом якоре даже в ghost-режиме.
    let Some((anchor_id, _)) = hit_test_anchor_with_hidden(&tab.project, world, false) else {
        // Клик мимо якоря отменяет черновик, как в макете.
        if state.draft.take().is_some() {
            state.hover = CanvasHover::default();
            outcome.repaint = true;
        }
        return outcome;
    };
    match state.draft.clone() {
        None => {
            tab.click_anchor(anchor_id.clone());
            state.draft = Some(DraftPath {
                from: anchor_id,
                to_anchor: None,
                cursor_world: Some(world),
            });
            state.hover = CanvasHover::default();
            outcome.repaint = true;
        }
        Some(draft) if draft.from == anchor_id => {
            // Повторный клик по исходной точке отменяет черновик.
            state.draft = None;
            state.hover = CanvasHover::default();
            outcome.repaint = true;
        }
        Some(draft) => {
            let template = *state.active_path_template();
            match actions::add_path_with_template(tab, &draft.from, &anchor_id, &template) {
                Ok(_) => {
                    // Инструмент остаётся Road для следующего пути; inline-редактор
                    // названия не открывается.
                    state.draft = None;
                    state.hover = CanvasHover::default();
                    outcome.repaint = true;
                    outcome.toast = Some(Toast::success("Путь создан"));
                }
                Err(error) => {
                    outcome.toast = Some(Toast::alert(error.to_string()));
                    outcome.repaint = true;
                }
            }
        }
    }
    outcome
}

fn note_press(tab: &mut AtlasTab, state: &mut CanvasState, world: [f32; 2]) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    match actions::add_note(tab, world[0], world[1]) {
        Some(note_id) => {
            state.clear_tool_transients();
            let _ = actions::begin_inline_edit(tab, InlineTarget::NoteTitle(note_id));
            outcome.repaint = true;
            outcome.toast = Some(Toast::success(
                "Заметка добавлена — напишите заголовок и текст",
            ));
        }
        None => {
            outcome.toast = Some(Toast::alert("Достигнут лимит числа заметок в атласе"));
        }
    }
    outcome
}

// ----------------------------------------------------------------------
// Захват указателя: панорама, drag, рамка
// ----------------------------------------------------------------------

fn advance_capture(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    input: &CanvasInput,
    pointer_world: Option<[f32; 2]>,
    note_metrics: Option<NoteRequiredHeightMetric<'_>>,
) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    let Some(capture) = state.capture.clone() else {
        return outcome;
    };
    match capture {
        PointerCapture::Pan { last_screen, .. } => {
            if let Some(position) = input.pointer {
                let delta = position - last_screen;
                if delta != Vec2::ZERO {
                    tab.camera.pan_by([delta.x, delta.y]);
                    if let Some(PointerCapture::Pan {
                        last_screen: last, ..
                    }) = &mut state.capture
                    {
                        *last = position;
                    }
                    outcome.repaint = true;
                }
            }
        }
        PointerCapture::Drag {
            origin_world,
            origin_screen,
            started,
        } => {
            if let (Some(position), Some(world)) = (input.pointer, pointer_world) {
                let passed = started || position.distance(origin_screen) >= DRAG_THRESHOLD_PX;
                if passed {
                    let dx = world[0] - origin_world[0];
                    let dy = world[1] - origin_world[1];
                    let _ = match note_metrics {
                        Some(metrics) => {
                            actions::update_drag_with_note_metrics(tab, dx, dy, Some(metrics))
                        }
                        None => actions::update_drag(tab, dx, dy),
                    };
                    if let Some(PointerCapture::Drag { started: flag, .. }) = &mut state.capture {
                        *flag = true;
                    }
                    outcome.repaint = true;
                }
            }
        }
        PointerCapture::Marquee {
            origin_world,
            origin_screen,
            ..
        } => {
            if let (Some(position), Some(world)) = (input.pointer, pointer_world)
                && position.distance(origin_screen) >= DRAG_THRESHOLD_PX
            {
                state.marquee = Some(WorldRect::from_min_max(
                    [origin_world[0].min(world[0]), origin_world[1].min(world[1])],
                    [origin_world[0].max(world[0]), origin_world[1].max(world[1])],
                ));
                outcome.repaint = true;
            }
        }
    }
    outcome
}

/// Блоки (локации и заметки), чьи прямоугольники пересекают рамку `marquee`.
#[must_use]
pub fn blocks_in_marquee(project: &Project, marquee: WorldRect) -> Vec<BlockRef> {
    blocks_in_marquee_with_note_heights(project, marquee, None)
}

/// То же, что [`blocks_in_marquee`], с измеренными высотами заметок
/// (`NoteId -> эффективная высота в мировых px`).
#[must_use]
pub fn blocks_in_marquee_with_note_heights(
    project: &Project,
    marquee: WorldRect,
    note_heights: Option<&HashMap<NoteId, f32>>,
) -> Vec<BlockRef> {
    blocks_in_marquee_with_note_heights_and_hidden(project, marquee, note_heights, false)
}

/// То же, что [`blocks_in_marquee_with_note_heights`], с учётом режима показа
/// скрытых: при `include_hidden = false` эффективно скрытые блоки пропускаются.
#[must_use]
pub fn blocks_in_marquee_with_note_heights_and_hidden(
    project: &Project,
    marquee: WorldRect,
    note_heights: Option<&HashMap<NoteId, f32>>,
    include_hidden: bool,
) -> Vec<BlockRef> {
    let mut blocks = Vec::new();
    for location in &project.locations {
        if !include_hidden && effective_location_hidden(project, location) {
            continue;
        }
        if marquee.overlap_area(&location_card_rect(location), 0.0) > 0.0 {
            blocks.push(BlockRef::Location(location.id.clone()));
        }
    }
    for note in &project.notes {
        if !include_hidden && effective_note_hidden(project, note) {
            continue;
        }
        let height = note_heights
            .and_then(|heights| heights.get(&note.id).copied())
            .unwrap_or_else(|| note_height(note));
        let rect = WorldRect::new(note.x, note.y, note_width(note), height);
        if marquee.overlap_area(&rect, 0.0) > 0.0 {
            blocks.push(BlockRef::Note(note.id.clone()));
        }
    }
    blocks
}

fn finish_capture(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    _input: &CanvasInput,
    _pointer_world: Option<[f32; 2]>,
    note_heights: Option<&HashMap<NoteId, f32>>,
) -> InputOutcome {
    let Some(capture) = state.capture.take() else {
        return InputOutcome::default();
    };
    let mut outcome = InputOutcome::default();
    match capture {
        PointerCapture::Pan { .. } => {
            outcome.repaint = true;
        }
        PointerCapture::Drag { .. } => {
            if tab.drag.is_some() {
                let _ = actions::end_drag(tab);
            }
            outcome.repaint = true;
        }
        PointerCapture::Marquee { additive, .. } => {
            if let Some(rect) = state.marquee.take() {
                let blocks = blocks_in_marquee_with_note_heights_and_hidden(
                    &tab.project,
                    rect,
                    note_heights,
                    state.show_hidden,
                );
                tab.select_blocks(blocks, additive);
                outcome.repaint = true;
            }
            state.marquee = None;
        }
    }
    state.hover = CanvasHover::default();
    outcome
}

// ----------------------------------------------------------------------
// Клавиатура
// ----------------------------------------------------------------------

fn handle_escape(tab: &mut AtlasTab, state: &mut CanvasState) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    if let Some(capture) = state.capture.take() {
        match capture {
            PointerCapture::Drag { .. } => {
                let _ = actions::cancel_drag(tab);
            }
            PointerCapture::Marquee { .. } | PointerCapture::Pan { .. } => {
                state.marquee = None;
            }
        }
        state.hover = CanvasHover::default();
        state.ghost = None;
        outcome.repaint = true;
        return outcome;
    }
    if state.draft.is_some() {
        state.draft = None;
        state.hover = CanvasHover::default();
        outcome.repaint = true;
        return outcome;
    }
    if state.marquee.is_some() {
        state.marquee = None;
        outcome.repaint = true;
        return outcome;
    }
    if tab.tool != Tool::Select {
        tab.tool = Tool::Select;
        state.clear_tool_transients();
        outcome.repaint = true;
        return outcome;
    }
    if !tab.selection.is_empty() {
        tab.clear_selection();
        state.hover = CanvasHover::default();
        outcome.repaint = true;
    }
    outcome
}

fn undo_action(tab: &mut AtlasTab, state: &mut CanvasState) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    if tab.undo() {
        state.clear_tool_transients();
        state.capture = None;
        outcome.repaint = true;
    }
    outcome
}

fn redo_action(tab: &mut AtlasTab, state: &mut CanvasState) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    if tab.redo() {
        state.clear_tool_transients();
        state.capture = None;
        outcome.repaint = true;
    }
    outcome
}

fn group_selection_action(tab: &mut AtlasTab) -> InputOutcome {
    let mut outcome = InputOutcome::default();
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
    outcome
}

fn ungroup_selection_action(tab: &mut AtlasTab) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    if let Some(group_id) = selection_group_id(&tab.project, &tab.selection)
        && actions::ungroup(tab, &group_id)
    {
        outcome.repaint = true;
        outcome.toast = Some(Toast::success("Группа разгруппирована"));
    }
    outcome
}

fn handle_hotkey(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    viewport: Rect,
    key: CanvasKey,
) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    if key.alt {
        return outcome;
    }
    if key.ctrl {
        match key.key {
            Key::Z if key.shift => outcome.merge(redo_action(tab, state)),
            Key::Z => outcome.merge(undo_action(tab, state)),
            Key::Y => outcome.merge(redo_action(tab, state)),
            Key::S => outcome.save_requested = true,
            Key::O => outcome.open_requested = true,
            Key::C if !key.shift => outcome.copy_requested = true,
            Key::V if !key.shift => outcome.paste_requested = true,
            Key::D if !key.shift => outcome.duplicate_requested = true,
            Key::F if !key.shift => outcome.search_requested = true,
            Key::G if key.shift => outcome.merge(ungroup_selection_action(tab)),
            Key::G => outcome.merge(group_selection_action(tab)),
            Key::CloseBracket if actions::bring_to_front(tab) => outcome.repaint = true,
            Key::OpenBracket if actions::send_to_back(tab) => outcome.repaint = true,
            _ => {}
        }
        return outcome;
    }
    match key.key {
        Key::V if set_tool(tab, state, Tool::Select) => outcome.repaint = true,
        Key::H if set_tool(tab, state, Tool::Hand) => outcome.repaint = true,
        Key::P if set_tool(tab, state, Tool::Point) => outcome.repaint = true,
        Key::R if set_tool(tab, state, Tool::Road) => outcome.repaint = true,
        Key::T if set_tool(tab, state, Tool::Note) => outcome.repaint = true,
        Key::F if fit_atlas(tab, viewport) => outcome.repaint = true,
        Key::CloseBracket if actions::bring_forward(tab) => outcome.repaint = true,
        Key::OpenBracket if actions::send_backward(tab) => outcome.repaint = true,
        Key::Delete | Key::Backspace => {
            outcome.merge(request_delete_selection(tab, state));
        }
        Key::Plus | Key::Equals if zoom_by(tab, viewport, ZOOM_BUTTON_FACTOR) => {
            outcome.repaint = true;
        }
        Key::Minus if zoom_by(tab, viewport, 1.0 / ZOOM_BUTTON_FACTOR) => {
            outcome.repaint = true;
        }
        _ => {}
    }
    outcome
}

/// Переключает активный инструмент и сбрасывает черновик/призрак/рамку/наведение.
///
/// Возвращает `true`, если инструмент изменился.
pub fn set_tool(tab: &mut AtlasTab, state: &mut CanvasState, tool: Tool) -> bool {
    if tab.tool == tool {
        return false;
    }
    tab.tool = tool;
    state.clear_tool_transients();
    true
}

// ----------------------------------------------------------------------
// Камера: вписать, зум, 100%
// ----------------------------------------------------------------------

/// Мировые границы атласа для «Вписать»: карточки локаций и заметки.
///
/// `None`, если в проекте нет ни локаций, ни заметок (пустой атлас центрируется).
#[must_use]
pub fn project_bounds(project: &Project) -> Option<WorldRect> {
    let mut bounds: Option<WorldRect> = None;
    for location in &project.locations {
        let rect = location_card_rect(location);
        bounds = Some(match bounds {
            Some(existing) => existing.union(&rect),
            None => rect,
        });
    }
    for note in &project.notes {
        let rect = note_rect(note);
        bounds = Some(match bounds {
            Some(existing) => existing.union(&rect),
            None => rect,
        });
    }
    bounds
}

/// «Вписать весь атлас» (`F`): `Camera::fit_view` по границам проекта.
///
/// Для пустого проекта камера центрирует пустое полотно с масштабом 100%.
/// Возвращает `true`, если камера изменилась.
pub fn fit_atlas(tab: &mut AtlasTab, viewport: Rect) -> bool {
    let size = [viewport.width().max(0.0), viewport.height().max(0.0)];
    if size[0] <= 0.0 || size[1] <= 0.0 {
        return false;
    }
    let before = tab.camera;
    let bounds = project_bounds(&tab.project).unwrap_or_default();
    tab.camera.fit_view(bounds, size);
    tab.camera != before
}

/// Зум к экранной точке `anchor` (абсолютные координаты окна) на множитель `factor`.
///
/// Мировая точка под `anchor` сохраняется (см. `Camera::zoom_at`). Возвращает
/// `true`, если масштаб изменился.
pub fn zoom_camera_at(tab: &mut AtlasTab, viewport: Rect, anchor: Pos2, factor: f32) -> bool {
    if !factor.is_finite() || factor <= 0.0 {
        return false;
    }
    let anchor_relative = [anchor.x - viewport.min.x, anchor.y - viewport.min.y];
    let before = tab.camera.zoom;
    tab.camera.zoom_at(anchor_relative, factor);
    tab.camera.zoom != before
}

/// Зум кнопками «+»/«−» относительно центра области полотна.
pub fn zoom_by(tab: &mut AtlasTab, viewport: Rect, factor: f32) -> bool {
    zoom_camera_at(tab, viewport, viewport.center(), factor)
}

/// Сбрасывает масштаб к 100%, сохраняя мировую точку в центре области полотна.
pub fn reset_zoom_100(tab: &mut AtlasTab, viewport: Rect) -> bool {
    let anchor = [
        viewport.center().x - viewport.min.x,
        viewport.center().y - viewport.min.y,
    ];
    let before = tab.camera;
    tab.camera.zoom_to(anchor, DEFAULT_ZOOM);
    tab.camera != before
}

// ----------------------------------------------------------------------
// Удаление с подтверждением
// ----------------------------------------------------------------------

fn blocks_count_text(count: usize) -> String {
    format!(
        "{count} {}",
        crate::ui::plural_ru(count as u64, "блок", "блока", "блоков")
    )
}

fn find_location<'a>(project: &'a Project, id: &LocationId) -> Option<&'a crate::model::Location> {
    project.locations.iter().find(|location| &location.id == id)
}

fn block_effectively_locked(project: &Project, block: &BlockRef) -> bool {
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

/// Запрашивает удаление текущего выделения (`Delete`/`Backspace`).
///
/// Локация, группа и множество блоков всегда требуют подтверждения (каскады);
/// точка — только если к ней привязаны пути; путь и заметка удаляются сразу.
pub fn request_delete_selection(tab: &mut AtlasTab, state: &mut CanvasState) -> InputOutcome {
    match tab.selection.clone() {
        Selection::Location(id) => request_delete_location(tab, state, &id),
        Selection::Anchor(id) => request_delete_anchor(tab, state, &id),
        Selection::Path(id) => request_delete_path(tab, state, &id),
        Selection::Note(id) => request_delete_note(tab, state, &id),
        Selection::Group(group_id) => request_delete_group(tab, state, &group_id),
        Selection::Multi(blocks) => {
            let mut blocks: Vec<BlockRef> = blocks
                .into_iter()
                .filter(|block| !block_effectively_locked(&tab.project, block))
                .collect();
            blocks.sort();
            if blocks.is_empty() {
                InputOutcome::default()
            } else {
                request_delete_blocks(tab, state, blocks)
            }
        }
        Selection::None => InputOutcome::default(),
    }
}

/// Запрашивает удаление локации с подтверждением каскада (точки, пути, открепление заметок).
pub fn request_delete_location(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    location_id: &LocationId,
) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    let Some(location) = find_location(&tab.project, location_id) else {
        return outcome;
    };
    if effective_location_locked(&tab.project, location) {
        return outcome;
    }
    let title = if location.title.trim().is_empty() {
        "Без названия"
    } else {
        location.title.trim()
    };
    let anchor_ids: std::collections::HashSet<AnchorId> = location
        .anchors
        .iter()
        .map(|anchor| anchor.id.clone())
        .collect();
    let anchor_count = location.anchors.len();
    let path_count = tab
        .project
        .paths
        .iter()
        .filter(|path| anchor_ids.contains(&path.from) || anchor_ids.contains(&path.to))
        .count();
    let attached_notes = tab
        .project
        .notes
        .iter()
        .filter(|note| {
            note.attachment
                .as_ref()
                .is_some_and(|attachment| match attachment {
                    NoteAttachment::Location {
                        location_id: attached,
                        ..
                    } => attached == location_id,
                    NoteAttachment::Anchor { anchor_id, .. } => anchor_ids.contains(anchor_id),
                    NoteAttachment::Path { .. } | NoteAttachment::Group { .. } => false,
                })
        })
        .count();
    let mut lost = Vec::new();
    if anchor_count > 0 {
        lost.push(format!(
            "{anchor_count} {}",
            crate::ui::plural_ru(anchor_count as u64, "точка", "точки", "точек")
        ));
    }
    if path_count > 0 {
        lost.push(format!(
            "{path_count} {}",
            crate::ui::plural_ru(path_count as u64, "путь", "пути", "путей")
        ));
    }
    let mut message = String::from("Картинка, рамка и табличка будут убраны с полотна.");
    if !lost.is_empty() {
        message.push_str(&format!(
            " Вместе с ней будут удалены: {}.",
            lost.join(", ")
        ));
    }
    if attached_notes > 0 {
        message.push_str(" Прикреплённые заметки останутся на полотне.");
    }
    message.push_str(" Действие можно отменить кнопкой «Отменить».");
    state.pending_delete_fresh = false;
    state.pending_delete = Some(PendingDelete {
        title: format!("Удалить локацию «{title}»?"),
        message,
        confirm_label: "Удалить локацию".to_owned(),
        cancel_label: "Отмена".to_owned(),
        action: DeleteAction::Location(location_id.clone()),
    });
    outcome.repaint = true;
    outcome
}

/// Запрашивает удаление точки привязки.
///
/// Если к точке привязаны пути — показывает подтверждение каскада; иначе удаляет сразу.
pub fn request_delete_anchor(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    anchor_id: &AnchorId,
) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    let Some((location, anchor)) = crate::geometry::find_anchor(&tab.project, anchor_id) else {
        return outcome;
    };
    if effective_location_locked(&tab.project, location) {
        return outcome;
    }
    let name = if anchor.name.trim().is_empty() {
        "Точка"
    } else {
        anchor.name.trim()
    };
    let attached = tab
        .project
        .paths
        .iter()
        .filter(|path| &path.from == anchor_id || &path.to == anchor_id)
        .count();
    if attached == 0 {
        if actions::delete_anchor(tab, anchor_id) {
            state.clear_tool_transients();
            outcome.repaint = true;
            outcome.toast = Some(Toast::success("Точка удалена"));
        }
        return outcome;
    }
    let message = if attached == 1 {
        format!("К точке «{name}» привязан 1 путь. Он тоже будет удалён.")
    } else {
        format!(
            "К точке «{name}» привязано {attached} {}. {} тоже {} удалён{}.",
            crate::ui::plural_ru(attached as u64, "путь", "пути", "путей"),
            if attached % 10 == 1 && attached % 100 != 11 {
                "Он"
            } else {
                "Они"
            },
            if attached % 10 == 1 && attached % 100 != 11 {
                "будет"
            } else {
                "будут"
            },
            if attached % 10 == 1 && attached % 100 != 11 {
                ""
            } else {
                "ы"
            }
        )
    };
    state.pending_delete_fresh = false;
    state.pending_delete = Some(PendingDelete {
        title: "Удалить точку привязки?".to_owned(),
        message,
        confirm_label: "Удалить точку".to_owned(),
        cancel_label: "Отмена".to_owned(),
        action: DeleteAction::Anchor(anchor_id.clone()),
    });
    outcome.repaint = true;
    outcome
}

/// Удаляет путь сразу (без каскадов); возвращает тост об успехе.
pub fn request_delete_path(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    path_id: &PathId,
) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    if actions::delete_path(tab, path_id) {
        state.clear_tool_transients();
        outcome.repaint = true;
        outcome.toast = Some(Toast::success("Путь удалён"));
    }
    outcome
}

/// Удаляет заметку сразу; опустевшая группа удаляется действием `delete_note`.
pub fn request_delete_note(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    note_id: &NoteId,
) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    if actions::delete_note(tab, note_id) {
        state.clear_tool_transients();
        outcome.repaint = true;
        outcome.toast = Some(Toast::success("Заметка удалена"));
    }
    outcome
}

/// Запрашивает удаление группы: подтверждение, затем удаление всех участников одной
/// транзакцией истории.
pub fn request_delete_group(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    group_id: &crate::model::GroupId,
) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    let Some(group) = tab
        .project
        .groups
        .iter()
        .find(|group| &group.id == group_id)
    else {
        return outcome;
    };
    if effective_group_locked(&tab.project, group_id)
        || actions::group_has_locked_deletion_targets(&tab.project, group_id)
    {
        outcome.toast = Some(Toast::alert(
            "В группе есть заблокированные объекты — разблокируйте их",
        ));
        outcome.repaint = true;
        return outcome;
    }
    let members = Selection::Group(group_id.clone()).blocks(&tab.project);
    if members.is_empty() {
        return outcome;
    }
    let name = if group.name.trim().is_empty() {
        "Группа"
    } else {
        group.name.trim()
    };
    state.pending_delete_fresh = false;
    state.pending_delete = Some(PendingDelete {
        title: format!("Удалить группу «{name}»?"),
        message: format!(
            "Будут удалены все участники группы: {}. Связанные точки и пути удаляются вместе с локациями. Действие можно отменить кнопкой «Отменить».",
            blocks_count_text(members.len())
        ),
        confirm_label: "Удалить группу".to_owned(),
        cancel_label: "Отмена".to_owned(),
        action: DeleteAction::Blocks(members),
    });
    outcome.repaint = true;
    outcome
}

/// Запрашивает удаление множества блоков (например, участников группы или
/// множественного выделения) одной транзакцией истории.
pub fn request_delete_blocks(
    _tab: &mut AtlasTab,
    state: &mut CanvasState,
    blocks: Vec<BlockRef>,
) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    if blocks.is_empty() {
        return outcome;
    }
    let count = blocks.len();
    state.pending_delete_fresh = false;
    state.pending_delete = Some(PendingDelete {
        title: "Удалить выбранные блоки?".to_owned(),
        message: format!(
            "Будут удалены: {}. Связанные точки и пути удаляются вместе с локациями; прикреплённые заметки останутся. Действие можно отменить кнопкой «Отменить».",
            blocks_count_text(count)
        ),
        confirm_label: "Удалить выбранное".to_owned(),
        cancel_label: "Отмена".to_owned(),
        action: DeleteAction::Blocks(blocks),
    });
    outcome.repaint = true;
    outcome
}

/// Подтверждает ожидающее удаление и выполняет его через `app::actions`.
///
/// Для группы/множества блоков все удаления объединяются в одну транзакцию истории.
pub fn confirm_pending_delete(tab: &mut AtlasTab, state: &mut CanvasState) -> InputOutcome {
    let Some(pending) = state.pending_delete.take() else {
        return InputOutcome::default();
    };
    state.pending_delete_fresh = false;
    let mut outcome = InputOutcome::default();
    match pending.action {
        DeleteAction::Location(location_id) => {
            if actions::delete_location(tab, &location_id) {
                outcome.repaint = true;
                outcome.toast = Some(Toast::success("Локация удалена"));
            }
        }
        DeleteAction::Anchor(anchor_id) => {
            if actions::delete_anchor(tab, &anchor_id) {
                outcome.repaint = true;
                outcome.toast = Some(Toast::success("Точка и связанные пути удалены"));
            }
        }
        DeleteAction::Blocks(blocks) => {
            let before = tab.project.clone();
            tab.history.begin_transaction(&before);
            let mut deleted = false;
            for block in &blocks {
                match block {
                    BlockRef::Location(location_id) => {
                        deleted |= actions::delete_location(tab, location_id);
                    }
                    BlockRef::Note(note_id) => {
                        deleted |= actions::delete_note(tab, note_id);
                    }
                }
            }
            let recorded = tab.history.commit_transaction(&tab.project);
            if deleted || recorded {
                outcome.repaint = true;
                outcome.toast = Some(Toast::success("Выделенные блоки удалены"));
            }
        }
    }
    state.clear_tool_transients();
    outcome
}

/// Отменяет ожидающее удаление без изменения проекта.
pub fn cancel_pending_delete(state: &mut CanvasState) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    state.pending_delete_fresh = false;
    if state.pending_delete.take().is_some() {
        outcome.repaint = true;
    }
    outcome
}
