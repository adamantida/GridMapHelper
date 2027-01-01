//! Левый док инструментов (48 px), нижняя строка состояния (28 px) и призрак
//! точки привязки.
//!
//! Док занимает место в раскладке (`Panel::left`): кнопки 36×36, иконки 18 px,
//! активный инструмент — `accent_soft` с иконкой `accent` и полосой-индикатором
//! 2 px слева, tooltip справа с названием и горячей клавишей. Строка состояния
//! (`Panel::bottom`) показывает подсказку активного инструмента слева, прогресс
//! AVIF и масштаб справа.
//!
//! Действия возвращают [`InputOutcome`]: переключение инструмента идёт через
//! [`super::input::set_tool`], масштаб — через `zoom_by`/`reset_zoom_100`/`fit_atlas`,
//! «Добавить изображение» — намерение `add_image_requested` для `App`.

use egui::{
    Align, Align2, Color32, Context, CornerRadius, Frame, Layout, Margin, Painter, Pos2, Rect,
    Response, RichText, Sense, Shadow, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};

use crate::app::state::{PATH_TEMPLATE_NAMES, Tool};
use crate::app::tab::AtlasTab;
use crate::geometry::Camera;
use crate::model::{PathRouting, PathShape, effective_location_hidden};
use crate::theme::palette::{ANCHOR_RADIUS, CONTROL_RADIUS, PANEL_RADIUS};
use crate::theme::{FontRole, palette};
use crate::ui::widgets::{
    keyboard_activated, paint_focus_ring, paint_rounded_closed_line, paint_rounded_line,
    truncate_text,
};

use super::input::{
    AnchorGhost, CanvasState, InputOutcome, ZOOM_BUTTON_FACTOR, fit_atlas, reset_zoom_100,
    set_tool, zoom_by,
};

// ----------------------------------------------------------------------
// Метрики дока и строки состояния
// ----------------------------------------------------------------------

/// Ширина левого дока инструментов (px).
pub const DOCK_WIDTH: f32 = 48.0;
/// Высота нижней строки состояния (px).
pub const STATUS_BAR_HEIGHT: f32 = 28.0;
/// Размер кнопки инструмента в доке (36×36).
pub const DOCK_BUTTON: f32 = 36.0;
/// Внутренний отступ дока (px).
pub const DOCK_PADDING: f32 = 6.0;
/// Промежуток между кнопками дока (px).
pub const DOCK_GAP: f32 = 4.0;
/// Размер линейных иконок инструментов (px).
pub const DOCK_ICON_SIZE: f32 = 18.0;
/// Высота разделителя между инструментами и «Добавить изображение» (px).
pub const DOCK_SEPARATOR_HEIGHT: f32 = 9.0;
/// Ширина линии разделителя дока (px).
pub const DOCK_SEPARATOR_WIDTH: f32 = 24.0;

/// Высота кнопок строки состояния (px).
pub const STATUS_BUTTON_HEIGHT: f32 = 24.0;
/// Размер квадратных кнопок масштаба «−»/«+» (24×24).
pub const ZOOM_BUTTON: f32 = 24.0;
/// Ширина кнопки-процента масштаба (px).
pub const ZOOM_LABEL_WIDTH: f32 = 52.0;
/// Горизонтальный отступ содержимого строки состояния (px).
pub const STATUS_PADDING: f32 = 8.0;
/// Промежуток между элементами масштаба (px).
pub const STATUS_GAP: f32 = 2.0;
/// Промежуток между прогрессом AVIF и масштабом (px).
pub const STATUS_PROGRESS_GAP: f32 = 12.0;
/// Промежуток между подсказкой слева и блоком прогресса/масштаба (px).
pub const STATUS_HINT_GAP: f32 = 12.0;
/// Горизонтальный внутренний отступ кнопки «Вписать» (px).
pub const FIT_BUTTON_PADDING: f32 = 8.0;
/// Размер иконок масштаба в строке состояния (px).
pub const STATUS_ICON_SIZE: f32 = 16.0;
/// Отступ tooltip дока вправо от кнопки (px).
pub const DOCK_TOOLTIP_GAP: f32 = 8.0;
/// Ширина компактной панели шаблонов путей (px).
pub const PATH_TEMPLATE_PANEL_WIDTH: f32 = 430.0;
/// Отступ панели шаблонов от края области полотна (px).
pub const PATH_TEMPLATE_PANEL_MARGIN: f32 = 12.0;

// ----------------------------------------------------------------------
// Чистая модель
// ----------------------------------------------------------------------

/// Кнопка инструмента на панели.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ToolButton {
    /// Инструмент, включаемый кнопкой.
    pub tool: Tool,
    /// Подпись тултипа.
    pub label: &'static str,
    /// Горячая клавиша (латинская буква, как в макете).
    pub shortcut: &'static str,
}

/// Порядок и подписи кнопок панели инструментов (V, H, P, R, T).
pub const TOOL_BUTTONS: [ToolButton; 5] = [
    ToolButton {
        tool: Tool::Select,
        label: "Выбор",
        shortcut: "V",
    },
    ToolButton {
        tool: Tool::Hand,
        label: "Панорама",
        shortcut: "H",
    },
    ToolButton {
        tool: Tool::Point,
        label: "Точка привязки",
        shortcut: "P",
    },
    ToolButton {
        tool: Tool::Road,
        label: "Путь со стрелкой",
        shortcut: "R",
    },
    ToolButton {
        tool: Tool::Note,
        label: "Заметка Мастера",
        shortcut: "T",
    },
];

/// Подпись кнопки «Добавить изображение» (без горячей клавиши).
pub const ADD_IMAGE_LABEL: &str = "Добавить изображение";

/// Текст подсказки для активного инструмента (как `HINT_META`/`updateHints` макета).
///
/// `draft_active` — в инструменте пути уже выбран исходный якорь;
/// `has_anchors` — в проекте есть хотя бы одна точка привязки.
#[must_use]
pub fn hint_text(tool: Tool, draft_active: bool, has_anchors: bool) -> &'static str {
    match tool {
        Tool::Select => "Тяните карточки · угол рамки — размер · Space — панорама",
        Tool::Hand => "Тяните полотно · колесо мыши — масштаб",
        Tool::Point => "Кликните по картинке, чтобы поставить точку · Esc — выйти",
        Tool::Road => {
            if draft_active {
                "Теперь выберите конечную точку на локации · Esc — отменить"
            } else if !has_anchors {
                "Сначала добавьте локацию и поставьте на ней точку привязки"
            } else {
                "Выберите начальную точку на локации · Esc — выйти"
            }
        }
        Tool::Note => "Кликните по свободному месту полотна, чтобы добавить заметку · Esc — выйти",
    }
}

// ----------------------------------------------------------------------
// Линейные иконки инструментов (единая сетка 18 px, штрих 1.5 px)
// ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolIcon {
    Cursor,
    Move,
    PinPlus,
    Route,
    Note,
    ImagePlus,
    Minus,
    Plus,
}

impl ToolIcon {
    const fn for_tool(tool: Tool) -> Self {
        match tool {
            Tool::Select => Self::Cursor,
            Tool::Hand => Self::Move,
            Tool::Point => Self::PinPlus,
            Tool::Road => Self::Route,
            Tool::Note => Self::Note,
        }
    }
}

fn paint_tool_icon(painter: &Painter, center: Pos2, size: f32, icon: ToolIcon, color: Color32) {
    let s = size.max(8.0);
    let stroke = Stroke::new(1.5, color);
    let pt = |x: f32, y: f32| -> Pos2 { pos2(center.x + x * s, center.y + y * s) };
    let line = |points: &[(f32, f32)]| {
        let points: Vec<Pos2> = points.iter().map(|&(x, y)| pt(x, y)).collect();
        paint_rounded_line(painter, &points, stroke);
    };
    let closed = |points: &[(f32, f32)]| {
        let points: Vec<Pos2> = points.iter().map(|&(x, y)| pt(x, y)).collect();
        paint_rounded_closed_line(painter, &points, stroke);
    };
    match icon {
        ToolIcon::Cursor => {
            closed(&[
                (-0.30, -0.42),
                (-0.30, 0.34),
                (-0.10, 0.15),
                (0.04, 0.43),
                (0.16, 0.37),
                (0.02, 0.10),
                (0.27, 0.10),
            ]);
        }
        ToolIcon::Move => {
            line(&[(-0.42, 0.0), (0.42, 0.0)]);
            line(&[(0.0, -0.42), (0.0, 0.42)]);
            line(&[(-0.14, -0.28), (0.0, -0.42), (0.14, -0.28)]);
            line(&[(-0.14, 0.28), (0.0, 0.42), (0.14, 0.28)]);
            line(&[(-0.28, -0.14), (-0.42, 0.0), (-0.28, 0.14)]);
            line(&[(0.28, -0.14), (0.42, 0.0), (0.28, 0.14)]);
        }
        ToolIcon::PinPlus => {
            painter.circle_stroke(pt(0.0, -0.10), 0.22 * s, stroke);
            line(&[(-0.165, 0.06), (0.0, 0.42)]);
            line(&[(0.165, 0.06), (0.0, 0.42)]);
            line(&[(-0.09, -0.10), (0.09, -0.10)]);
            line(&[(0.0, -0.19), (0.0, -0.01)]);
        }
        ToolIcon::Route => {
            let p0 = (-0.38, 0.32);
            let p1 = (-0.12, 0.40);
            let p2 = (-0.08, -0.22);
            let p3 = (0.26, -0.30);
            let mut curve = Vec::with_capacity(17);
            for step in 0..=16 {
                let t = step as f32 / 16.0;
                let u = 1.0 - t;
                let x = u * u * u * p0.0
                    + 3.0 * u * u * t * p1.0
                    + 3.0 * u * t * t * p2.0
                    + t * t * t * p3.0;
                let y = u * u * u * p0.1
                    + 3.0 * u * u * t * p1.1
                    + 3.0 * u * t * t * p2.1
                    + t * t * t * p3.1;
                curve.push(pt(x, y));
            }
            paint_rounded_line(painter, &curve, stroke);
            line(&[(0.153, -0.181), (0.26, -0.30), (0.112, -0.359)]);
        }
        ToolIcon::Note => {
            closed(&[
                (-0.30, -0.42),
                (0.08, -0.42),
                (0.30, -0.20),
                (0.30, 0.42),
                (-0.30, 0.42),
            ]);
            line(&[(0.08, -0.42), (0.08, -0.20), (0.30, -0.20)]);
            line(&[(-0.16, 0.02), (0.16, 0.02)]);
            line(&[(-0.16, 0.20), (0.08, 0.20)]);
        }
        ToolIcon::ImagePlus => {
            painter.rect_stroke(
                Rect::from_min_max(pt(-0.42, -0.16), pt(0.24, 0.42)),
                CornerRadius::same(2),
                stroke,
                StrokeKind::Inside,
            );
            painter.circle_filled(pt(-0.25, 0.04), stroke.width * 0.65, color);
            line(&[
                (-0.34, 0.32),
                (-0.14, 0.08),
                (0.0, 0.22),
                (0.08, 0.14),
                (0.19, 0.27),
            ]);
            line(&[(0.23, -0.32), (0.47, -0.32)]);
            line(&[(0.35, -0.44), (0.35, -0.20)]);
        }
        ToolIcon::Minus => {
            line(&[(-0.36, 0.0), (0.36, 0.0)]);
        }
        ToolIcon::Plus => {
            line(&[(-0.36, 0.0), (0.36, 0.0)]);
            line(&[(0.0, -0.36), (0.0, 0.36)]);
        }
    }
}

// ----------------------------------------------------------------------
// Призрак точки привязки
// ----------------------------------------------------------------------

/// Рисует призрак точки привязки (инструмент `P`) в экранных координатах.
///
/// Единственный владелец отрисовки призрака: `App` вызывает эту функцию
/// painter-ом полотна (`CentralPanel`) после `render_canvas`, поэтому призрак
/// остаётся поверх полотна, но под панелями. Круг радиусом `ANCHOR_RADIUS`,
/// пунктирное кольцо 1.5 px `pin_ghost_border`, заливка `pin_ghost_bg` и плюс
/// `pin_ghost_plus`; ореола нет.
pub fn paint_anchor_ghost(painter: &Painter, viewport: Rect, camera: Camera, ghost: &AnchorGhost) {
    let p = palette();
    let screen = camera.world_to_screen(ghost.world);
    let center = pos2(viewport.min.x + screen[0], viewport.min.y + screen[1]);
    let zoom = camera.zoom.clamp(0.35, 2.2);
    let radius = ANCHOR_RADIUS * zoom;
    painter.circle_filled(center, radius, p.pin_ghost_bg);
    let mut ring = Vec::with_capacity(25);
    for step in 0..=24 {
        let angle = step as f32 / 24.0 * std::f32::consts::TAU;
        ring.push(center + vec2(angle.cos(), angle.sin()) * radius);
    }
    painter.extend(egui::Shape::dashed_line(
        &ring,
        Stroke::new(1.5 * zoom, p.pin_ghost_border),
        3.0 * zoom,
        4.0 * zoom,
    ));
    let arm = 4.5 * zoom;
    let stroke = Stroke::new(1.6 * zoom, p.pin_ghost_plus);
    painter.line_segment([center + vec2(-arm, 0.0), center + vec2(arm, 0.0)], stroke);
    painter.line_segment([center + vec2(0.0, -arm), center + vec2(0.0, arm)], stroke);
}

// ----------------------------------------------------------------------
// Панель шаблонов путей (инструмент Road)
// ----------------------------------------------------------------------

const fn path_shape_label(shape: PathShape) -> &'static str {
    match shape {
        PathShape::Curved => "Изгибистая",
        PathShape::Flex => "Гибкая",
        PathShape::Angular => "Угловая",
    }
}

const fn path_routing_label(routing: PathRouting) -> &'static str {
    match routing {
        PathRouting::Over => "По картинке",
        PathRouting::Around => "В обход",
    }
}

/// Компактная панель шаблонов путей поверх полотна (инструмент `Tool::Road`).
///
/// `App` вызывает её после `render_canvas` при активном инструменте пути.
/// Панель живёт на переднем слое egui (`Order::Foreground`), поэтому
/// `read_canvas_input` игнорирует указатель над ней. Три кнопки-шаблона
/// (`PATH_TEMPLATE_NAMES`), выбор формы/прохождения и переключатель направления
/// для выбранного шаблона пишут в `state.path_templates`/`selected_path_template`.
pub fn show_path_template_panel(
    ctx: &Context,
    viewport: Rect,
    state: &mut CanvasState,
) -> InputOutcome {
    let p = palette();
    let mut outcome = InputOutcome::default();
    if viewport.width() < 240.0 || viewport.height() < 96.0 || state.pending_delete.is_some() {
        return outcome;
    }
    let width = PATH_TEMPLATE_PANEL_WIDTH
        .min((viewport.width() - 2.0 * PATH_TEMPLATE_PANEL_MARGIN).max(220.0));
    let pos = pos2(
        viewport.left() + PATH_TEMPLATE_PANEL_MARGIN,
        viewport.top() + PATH_TEMPLATE_PANEL_MARGIN,
    );
    let area = egui::Area::new(egui::Id::unique("gridmap_path_template_panel"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .movable(false)
        .interactable(true)
        .constrain(false);
    area.show(ctx, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 6.0);
        Frame::new()
            .fill(p.panel_2)
            .stroke(Stroke::new(1.0, p.line))
            .corner_radius(CornerRadius::same(PANEL_RADIUS as u8))
            .inner_margin(Margin::same(8))
            .shadow(Shadow {
                offset: [0, 6],
                blur: 16,
                spread: 0,
                color: p.floating_shadow,
            })
            .show(ui, |ui| {
                ui.set_width(width);
                ui.label(
                    RichText::new("Шаблон пути")
                        .font(FontRole::SansMedium.font_id(11.5))
                        .color(p.muted),
                );
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
                    let button_width = ((width - 2.0 * 4.0) / 3.0).max(48.0);
                    for (index, name) in PATH_TEMPLATE_NAMES.iter().enumerate() {
                        let selected = state.selected_path_template.min(2) == index;
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(button_width, 26.0), Sense::click());
                        let hovered = response.hovered();
                        let keyboard = keyboard_activated(ui, &response);
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::RadioButton,
                                true,
                                selected,
                                *name,
                            )
                        });
                        let painter = ui.painter();
                        let fill = if selected {
                            p.accent_soft
                        } else if hovered {
                            p.surface_hover
                        } else {
                            Color32::TRANSPARENT
                        };
                        let radius = CornerRadius::same(CONTROL_RADIUS as u8);
                        painter.rect_filled(rect, radius, fill);
                        if selected {
                            painter.rect_stroke(
                                rect,
                                radius,
                                Stroke::new(1.0, p.accent_border),
                                StrokeKind::Inside,
                            );
                        }
                        if response.has_focus() {
                            paint_focus_ring(painter, rect, CONTROL_RADIUS);
                        }
                        painter.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            *name,
                            FontRole::SansMedium.font_id(11.5),
                            if selected { p.accent } else { p.text_2 },
                        );
                        if (response.clicked() || keyboard) && state.selected_path_template != index
                        {
                            state.selected_path_template = index;
                            outcome.repaint = true;
                        }
                    }
                });
                let selected_index = state.selected_path_template.min(2);
                let original = state.path_templates[selected_index];
                let mut template = original;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    ui.label(
                        RichText::new("Форма")
                            .font(FontRole::Sans.font_id(11.5))
                            .color(p.muted),
                    );
                    egui::ComboBox::from_id_salt("gridmap_path_template_shape")
                        .width(104.0)
                        .selected_text(path_shape_label(template.shape))
                        .show_ui(ui, |ui| {
                            for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
                                ui.selectable_value(
                                    &mut template.shape,
                                    shape,
                                    path_shape_label(shape),
                                );
                            }
                        });
                    ui.label(
                        RichText::new("Прохождение")
                            .font(FontRole::Sans.font_id(11.5))
                            .color(p.muted),
                    );
                    egui::ComboBox::from_id_salt("gridmap_path_template_routing")
                        .width(104.0)
                        .selected_text(path_routing_label(template.routing))
                        .show_ui(ui, |ui| {
                            for routing in [PathRouting::Over, PathRouting::Around] {
                                ui.selectable_value(
                                    &mut template.routing,
                                    routing,
                                    path_routing_label(routing),
                                );
                            }
                        });
                    let mut bidirectional = template.bidirectional;
                    if ui.checkbox(&mut bidirectional, "В обе стороны").changed() {
                        template.bidirectional = bidirectional;
                    }
                });
                if template != original {
                    state.path_templates[selected_index] = template;
                    outcome.repaint = true;
                }
            });
    });
    outcome
}

// ----------------------------------------------------------------------
// Отрисовка дока и строки состояния
// ----------------------------------------------------------------------

fn show_dock_tooltip(response: &Response, anchor: Rect, label: &str, shortcut: &str) {
    let p = palette();
    let mut tooltip = egui::Tooltip::always_open(
        response.ctx.clone(),
        response.layer_id,
        response.id,
        egui::PopupAnchor::ParentRect(anchor),
    );
    tooltip.popup = tooltip
        .popup
        .align(egui::RectAlign::RIGHT)
        .gap(DOCK_TOOLTIP_GAP)
        .frame(
            Frame::new()
                .fill(p.panel_2)
                .stroke(Stroke::new(1.0, p.line))
                .corner_radius(CornerRadius::same(PANEL_RADIUS as u8))
                .inner_margin(Margin::symmetric(10, 7))
                .shadow(Shadow {
                    offset: [0, 6],
                    blur: 16,
                    spread: 0,
                    color: p.floating_shadow,
                }),
        );
    tooltip.show(|ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            ui.label(
                RichText::new(label)
                    .font(FontRole::SansMedium.font_id(12.0))
                    .color(p.text),
            );
            if !shortcut.is_empty() {
                Frame::new()
                    .fill(p.panel_3)
                    .stroke(Stroke::new(1.0, p.line))
                    .corner_radius(CornerRadius::same(CONTROL_RADIUS as u8))
                    .inner_margin(Margin::symmetric(5, 2))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(shortcut)
                                .font(FontRole::MonoBold.font_id(9.5))
                                .color(p.accent_bright),
                        );
                    });
            }
        });
    });
}

/// Рисует плоскую поверхность дока (`panel` + правая линия 1 px `line`)
/// и возвращает её прямоугольник.
fn paint_dock_surface(ui: &mut Ui) -> Rect {
    let p = palette();
    let width = ui.available_width().max(DOCK_WIDTH);
    let height = ui.available_height().max(0.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, p.panel);
    painter.line_segment(
        [
            pos2(rect.right() - 0.5, rect.top()),
            pos2(rect.right() - 0.5, rect.bottom()),
        ],
        Stroke::new(1.0, p.line),
    );
    rect
}

/// Рисует пустую поверхность дока, когда нет активной вкладки: фон `panel`
/// и правая разделительная линия 1 px `line`.
pub fn show_empty_tool_dock(ui: &mut Ui) {
    let _ = paint_dock_surface(ui);
}

/// Рисует содержимое левого дока инструментов (`Panel::left`, ширина
/// [`DOCK_WIDTH`]): плоская панель `panel` с правой линией 1 px `line`,
/// кнопки 36×36 с шагом 4 px и отступом 6 px.
pub fn show_tool_dock(ui: &mut Ui, tab: &mut AtlasTab, state: &mut CanvasState) -> InputOutcome {
    let p = palette();
    let mut outcome = InputOutcome::default();
    let rect = paint_dock_surface(ui);
    let width = rect.width();
    let height = rect.height();
    if width < DOCK_BUTTON || height < DOCK_BUTTON {
        return outcome;
    }
    let interactive = state.pending_delete.is_none();
    let content = Rect::from_min_size(
        pos2(rect.left() + DOCK_PADDING, rect.top() + DOCK_PADDING),
        vec2(DOCK_BUTTON, (height - 2.0 * DOCK_PADDING).max(0.0)),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(content)
            .layout(Layout::top_down(Align::Center)),
        |ui| {
            ui.set_clip_rect(rect);
            ui.spacing_mut().item_spacing = vec2(0.0, DOCK_GAP);
            for button in &TOOL_BUTTONS {
                let (button_rect, response) =
                    ui.allocate_exact_size(Vec2::splat(DOCK_BUTTON), Sense::click());
                let active = tab.tool == button.tool;
                let hovered = response.hovered();
                let focused = response.has_focus();
                let keyboard = keyboard_activated(ui, &response);
                let clicked = interactive && (response.clicked() || keyboard);
                let painter = ui.painter().clone();
                let radius = CornerRadius::same(CONTROL_RADIUS as u8);
                if active {
                    painter.rect_filled(button_rect, radius, p.accent_soft);
                    let indicator = Rect::from_min_max(
                        pos2(button_rect.left(), button_rect.top() + 6.0),
                        pos2(button_rect.left() + 2.0, button_rect.bottom() - 6.0),
                    );
                    painter.rect_filled(indicator, CornerRadius::same(1), p.accent);
                } else if hovered {
                    painter.rect_filled(button_rect, radius, p.surface_hover);
                }
                if focused {
                    paint_focus_ring(&painter, button_rect, CONTROL_RADIUS);
                }
                let icon_color = if active {
                    p.accent
                } else if hovered {
                    p.text
                } else {
                    p.text_2
                };
                paint_tool_icon(
                    &painter,
                    button_rect.center(),
                    DOCK_ICON_SIZE,
                    ToolIcon::for_tool(button.tool),
                    icon_color,
                );
                if hovered && interactive {
                    show_dock_tooltip(&response, button_rect, button.label, button.shortcut);
                }
                if clicked && set_tool(tab, state, button.tool) {
                    outcome.repaint = true;
                }
            }

            let (separator, _) =
                ui.allocate_exact_size(vec2(DOCK_BUTTON, DOCK_SEPARATOR_HEIGHT), Sense::hover());
            let y = separator.center().y;
            let half = DOCK_SEPARATOR_WIDTH * 0.5;
            ui.painter().line_segment(
                [
                    pos2(separator.center().x - half, y),
                    pos2(separator.center().x + half, y),
                ],
                Stroke::new(1.0, p.line),
            );

            let (add_rect, add_response) =
                ui.allocate_exact_size(Vec2::splat(DOCK_BUTTON), Sense::click());
            let add_hovered = add_response.hovered();
            let add_focused = add_response.has_focus();
            let add_keyboard = keyboard_activated(ui, &add_response);
            let painter = ui.painter().clone();
            let radius = CornerRadius::same(CONTROL_RADIUS as u8);
            if add_hovered {
                painter.rect_filled(add_rect, radius, p.surface_hover);
            }
            if add_focused {
                paint_focus_ring(&painter, add_rect, CONTROL_RADIUS);
            }
            let icon_color = if add_hovered { p.text } else { p.text_2 };
            paint_tool_icon(
                &painter,
                add_rect.center(),
                DOCK_ICON_SIZE,
                ToolIcon::ImagePlus,
                icon_color,
            );
            if add_hovered && interactive {
                show_dock_tooltip(&add_response, add_rect, ADD_IMAGE_LABEL, "");
            }
            if interactive && (add_response.clicked() || add_keyboard) {
                outcome.add_image_requested = true;
                outcome.repaint = true;
            }
        },
    );
    outcome
}

fn status_icon_button(ui: &mut Ui, icon: ToolIcon, tooltip: &str) -> bool {
    let p = palette();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(ZOOM_BUTTON), Sense::click());
    let hovered = response.hovered();
    let focused = response.has_focus();
    let keyboard = keyboard_activated(ui, &response);
    let clicked = response.clicked() || keyboard;
    let painter = ui.painter().clone();
    if hovered {
        painter.rect_filled(
            rect,
            CornerRadius::same(CONTROL_RADIUS as u8),
            p.surface_hover,
        );
    }
    if focused {
        paint_focus_ring(&painter, rect, CONTROL_RADIUS);
    }
    let color = if hovered || focused { p.text } else { p.text_2 };
    paint_tool_icon(&painter, rect.center(), STATUS_ICON_SIZE, icon, color);
    let _ = response.on_hover_text(tooltip);
    clicked
}

fn status_zoom_label(ui: &mut Ui, zoom: f32) -> bool {
    let p = palette();
    let (rect, response) =
        ui.allocate_exact_size(vec2(ZOOM_LABEL_WIDTH, ZOOM_BUTTON), Sense::click());
    let hovered = response.hovered();
    let focused = response.has_focus();
    let keyboard = keyboard_activated(ui, &response);
    let clicked = response.clicked() || keyboard;
    let painter = ui.painter().clone();
    if hovered {
        painter.rect_filled(
            rect,
            CornerRadius::same(CONTROL_RADIUS as u8),
            p.surface_hover,
        );
    }
    if focused {
        paint_focus_ring(&painter, rect, CONTROL_RADIUS);
    }
    let label = format!("{}%", (zoom * 100.0).round() as i32);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontRole::Mono.font_id(11.5),
        p.text,
    );
    let _ = response.on_hover_text("Сбросить масштаб до 100%");
    clicked
}

fn status_fit_button(ui: &mut Ui) -> bool {
    let p = palette();
    let font = FontRole::SansMedium.font_id(11.5);
    let text_w = ui
        .painter()
        .layout_no_wrap("Вписать".to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let width = (text_w + FIT_BUTTON_PADDING * 2.0).max(ZOOM_BUTTON);
    let (rect, response) = ui.allocate_exact_size(vec2(width, ZOOM_BUTTON), Sense::click());
    let hovered = response.hovered();
    let focused = response.has_focus();
    let keyboard = keyboard_activated(ui, &response);
    let clicked = response.clicked() || keyboard;
    let painter = ui.painter().clone();
    if hovered {
        painter.rect_filled(
            rect,
            CornerRadius::same(CONTROL_RADIUS as u8),
            p.surface_hover,
        );
    }
    if focused {
        paint_focus_ring(&painter, rect, CONTROL_RADIUS);
    }
    let color = if hovered || focused { p.text } else { p.text_2 };
    let galley = painter.layout_no_wrap("Вписать".to_owned(), font, color);
    painter.galley(
        pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        color,
    );
    let _ = response.on_hover_text("Показать весь атлас (F)");
    clicked
}

/// Рисует плоскую поверхность строки состояния (`panel` + верхняя линия 1 px
/// `line`) и возвращает её прямоугольник.
fn paint_status_bar_surface(ui: &mut Ui) -> Rect {
    let p = palette();
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, STATUS_BAR_HEIGHT), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, p.panel);
    painter.line_segment(
        [
            pos2(rect.left(), rect.top() + 0.5),
            pos2(rect.right(), rect.top() + 0.5),
        ],
        Stroke::new(1.0, p.line),
    );
    rect
}

/// Рисует пустую строку состояния, когда нет активной вкладки: фон `panel`
/// и верхняя разделительная линия 1 px `line`.
pub fn show_empty_status_bar(ui: &mut Ui) {
    let _ = paint_status_bar_surface(ui);
}

/// Рисует нижнюю строку состояния (`Panel::bottom`, высота
/// [`STATUS_BAR_HEIGHT`]): слева подсказка активного инструмента Inter 11.5
/// `muted` с обрезкой, справа прогресс AVIF (JetBrains Mono 11 `accent`) и
/// масштаб «−», процент, «+», «Вписать».
pub fn show_status_bar(
    ui: &mut Ui,
    tab: &mut AtlasTab,
    state: &CanvasState,
    viewport: Rect,
    encoding: Option<(usize, usize)>,
) -> InputOutcome {
    let p = palette();
    let mut outcome = InputOutcome::default();
    let rect = paint_status_bar_surface(ui);
    let painter = ui.painter().with_clip_rect(rect);
    if rect.width() <= 0.0 {
        return outcome;
    }
    let interactive = state.pending_delete.is_none();

    // Прогресс AVIF и масштаб справа.
    let progress_text = encoding.map(|(done, total)| format!("AVIF {done} из {total}"));
    let progress_galley = progress_text
        .as_ref()
        .map(|text| painter.layout_no_wrap(text.clone(), FontRole::Mono.font_id(11.0), p.accent));
    let progress_w = progress_galley
        .as_ref()
        .map(|galley| galley.size().x + STATUS_PROGRESS_GAP)
        .unwrap_or(0.0);

    let fit_font = FontRole::SansMedium.font_id(11.5);
    let fit_text_w = painter
        .layout_no_wrap("Вписать".to_owned(), fit_font, Color32::WHITE)
        .size()
        .x;
    let fit_w = (fit_text_w + FIT_BUTTON_PADDING * 2.0).max(ZOOM_BUTTON);
    let zoom_w =
        ZOOM_BUTTON + STATUS_GAP + ZOOM_LABEL_WIDTH + STATUS_GAP + ZOOM_BUTTON + STATUS_GAP + fit_w;
    let right_left =
        (rect.right() - STATUS_PADDING - (progress_w + zoom_w)).max(rect.left() + STATUS_PADDING);

    // Подсказка активного инструмента слева (без капсулы и иконки).
    let hint_left = rect.left() + STATUS_PADDING;
    let hint_max_w = right_left - STATUS_HINT_GAP - hint_left;
    if hint_max_w >= 16.0 {
        let has_anchors = tab.project.locations.iter().any(|location| {
            !effective_location_hidden(&tab.project, location) && !location.anchors.is_empty()
        });
        let hint = hint_text(tab.tool, state.draft.is_some(), has_anchors);
        let hint = if tab.tool == Tool::Road {
            let name = PATH_TEMPLATE_NAMES[state.selected_path_template.min(2)];
            format!("{hint} · шаблон «{name}»")
        } else {
            hint.to_owned()
        };
        let font = FontRole::Sans.font_id(11.5);
        let text = truncate_text(&painter, &hint, font.clone(), hint_max_w);
        let galley = painter.layout_no_wrap(text, font, p.muted);
        painter.galley(
            pos2(hint_left, rect.center().y - galley.size().y * 0.5),
            galley,
            p.muted,
        );
    }

    if let Some(galley) = progress_galley {
        painter.galley(
            pos2(right_left, rect.center().y - galley.size().y * 0.5),
            galley,
            p.accent,
        );
    }

    let controls_rect = Rect::from_min_size(
        pos2(
            right_left + progress_w,
            rect.top() + (STATUS_BAR_HEIGHT - STATUS_BUTTON_HEIGHT) * 0.5,
        ),
        vec2(zoom_w, STATUS_BUTTON_HEIGHT),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(controls_rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.set_clip_rect(rect);
            ui.spacing_mut().item_spacing = vec2(STATUS_GAP, 0.0);
            if status_icon_button(ui, ToolIcon::Minus, "Уменьшить масштаб")
                && interactive
                && zoom_by(tab, viewport, 1.0 / ZOOM_BUTTON_FACTOR)
            {
                outcome.repaint = true;
            }
            if status_zoom_label(ui, tab.camera.zoom)
                && interactive
                && reset_zoom_100(tab, viewport)
            {
                outcome.repaint = true;
            }
            if status_icon_button(ui, ToolIcon::Plus, "Увеличить масштаб")
                && interactive
                && zoom_by(tab, viewport, ZOOM_BUTTON_FACTOR)
            {
                outcome.repaint = true;
            }
            if status_fit_button(ui) && interactive && fit_atlas(tab, viewport) {
                outcome.repaint = true;
            }
        },
    );
    outcome
}
