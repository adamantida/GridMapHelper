//! Плавающая панель инструментов, зум/«Вписать» и подсказка полотна.
//!
//! Визуал повторяет макет: вертикальная «рельса» слева сверху (кнопки 42×42,
//! активная — латунная, подсказка-тултип справа), блок масштаба слева снизу
//! (`−`, процент, `+`, «Вписать») и пассивная подсказка по центру снизу.
//! Все элементы позиционируются относительно области полотна `viewport`
//! (без инспектора) и ограничиваются ею, поэтому не перекрывают инспектор.
//!
//! Действия возвращают [`InputOutcome`]: переключение инструмента идёт через
//! [`super::input::set_tool`], масштаб — через `zoom_by`/`reset_zoom_100`/`fit_atlas`,
//! «Добавить изображение» — намерение `add_image_requested` для `App` (Task 11).

use egui::{
    Align, Align2, Color32, Context, CornerRadius, Frame, Id, Key, Layout, Margin, Order, Painter,
    Pos2, Rect, RichText, Sense, Shadow, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::app::state::Tool;
use crate::app::tab::AtlasTab;
use crate::geometry::Camera;
use crate::theme::FontRole;
use crate::theme::palette::{ATLAS_MASTER, with_alpha};

use super::input::{
    AnchorGhost, CanvasState, InputOutcome, ZOOM_BUTTON_FACTOR, fit_atlas, reset_zoom_100,
    set_tool, zoom_by,
};
use super::text::{self, TextWrap};

// ----------------------------------------------------------------------
// Метрики панели (макет: .tool-rail / .tool-btn / .zoom-controls / .hint-pill)
// ----------------------------------------------------------------------

/// Ширина рельсы инструментов (кнопка 42 + отступы 7×2).
pub const RAIL_WIDTH: f32 = 56.0;
/// Высота рельсы инструментов (5 кнопок + разделитель + «Добавить изображение»).
pub const RAIL_HEIGHT: f32 = 297.0;
/// Размер кнопки инструмента (42×42).
pub const RAIL_BUTTON: f32 = 42.0;
/// Внутренний отступ рельсы (`padding: 7px`).
pub const RAIL_PADDING: f32 = 7.0;
/// Промежуток между кнопками (`gap: 4px`).
pub const RAIL_GAP: f32 = 4.0;
/// Высота разделителя с вертикальными отступами (`margin: 3px 7px`).
pub const RAIL_SEPARATOR_HEIGHT: f32 = 7.0;
/// Радиус рельсы (`border-radius: 17px`).
pub const RAIL_RADIUS: u8 = 17;
/// Радиус кнопки инструмента (`border-radius: 11px`).
pub const RAIL_BUTTON_RADIUS: f32 = 11.0;
/// Левый отступ рельсы на широкой области (`left: 16px`).
pub const RAIL_EDGE_LEFT: f32 = 16.0;
/// Верхний отступ рельсы на широкой области (`top: 20px`).
pub const RAIL_EDGE_TOP: f32 = 20.0;
/// Левый отступ рельсы на узкой области (`left: 12px`).
pub const RAIL_EDGE_LEFT_NARROW: f32 = 12.0;
/// Верхний отступ рельсы на узкой области (`top: 14px`).
pub const RAIL_EDGE_TOP_NARROW: f32 = 14.0;

/// Ширина блока масштаба (кнопки 29/48/29 + разделитель 9 + «Вписать» 80 + отступы).
pub const ZOOM_WIDTH: f32 = 213.0;
/// Высота блока масштаба (`height: 38px`).
pub const ZOOM_HEIGHT: f32 = 38.0;
/// Размер кнопок «−»/«+» (29×29).
pub const ZOOM_BUTTON: f32 = 29.0;
/// Ширина кнопки-процента (48 px).
pub const ZOOM_LABEL_WIDTH: f32 = 48.0;
/// Ширина разделителя с отступами (`margin: 0 4px`).
pub const ZOOM_SEPARATOR_WIDTH: f32 = 9.0;
/// Ширина кнопки «Вписать».
pub const FIT_BUTTON_WIDTH: f32 = 80.0;
/// Внутренний горизонтальный отступ блока масштаба (`padding: 0 5px`).
pub const ZOOM_PADDING: f32 = 5.0;
/// Радиус блока масштаба (`border-radius: 12px`).
pub const ZOOM_RADIUS: u8 = 12;
/// Радиус кнопок масштаба (`border-radius: 8px`).
pub const ZOOM_BUTTON_RADIUS: f32 = 8.0;
/// Левый отступ блока масштаба (`left: 88px`).
pub const ZOOM_EDGE_LEFT: f32 = 88.0;
/// Левый отступ блока масштаба на узкой области (`left: 80px`).
pub const ZOOM_EDGE_LEFT_NARROW: f32 = 80.0;
/// Нижний отступ блока масштаба (`bottom: 18px`).
pub const ZOOM_EDGE_BOTTOM: f32 = 18.0;
/// Нижний отступ блока масштаба на узкой области (`bottom: 12px`).
pub const ZOOM_EDGE_BOTTOM_NARROW: f32 = 12.0;

/// Высота плашки подсказки.
pub const HINT_HEIGHT: f32 = 38.0;
/// Максимальная ширина подсказки (`max-width: 560px`).
pub const HINT_MAX_WIDTH: f32 = 560.0;
/// Резерв по ширине области под рельсу и масштаб (`100% - 430px`).
pub const HINT_SIDE_RESERVE: f32 = 430.0;
/// Минимальная ширина области полотна, при которой показывается подсказка.
pub const HINT_MIN_VIEWPORT_WIDTH: f32 = 1000.0;
/// Горизонтальный отступ текста подсказки слева.
pub const HINT_PADDING_LEFT: f32 = 11.0;
/// Горизонтальный отступ текста подсказки справа.
pub const HINT_PADDING_RIGHT: f32 = 14.0;
/// Размер иконки подсказки.
pub const HINT_ICON_SIZE: f32 = 16.0;
/// Промежуток между иконкой и текстом подсказки.
pub const HINT_ICON_GAP: f32 = 8.0;

/// Ширина области, ниже которой включается компактная раскладка (`max-width: 680px`).
pub const NARROW_VIEWPORT_WIDTH: f32 = 680.0;
/// Отступ тултипа от рельсы (`left: calc(100% + 15px)`).
pub const TOOLTIP_GAP: f32 = 15.0;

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

/// Экранная раскладка плавающих элементов панели относительно области полотна.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToolRailLayout {
    /// Прямоугольник рельсы инструментов.
    pub rail_rect: Rect,
    /// Прямоугольник блока масштаба.
    pub zoom_rect: Rect,
    /// Максимальная область плашки подсказки; `None`, если область слишком узкая.
    pub hint_rect: Option<Rect>,
}

/// Раскладка плавающих элементов панели в области полотна `viewport`.
///
/// Координаты абсолютные (экранные) и считаются от `viewport.min`, поэтому
/// элементы остаются внутри полотна и не перекрывают инспектор. На узкой
/// области (< [`NARROW_VIEWPORT_WIDTH`]) отступы уменьшаются, подсказка скрывается
/// при ширине < [`HINT_MIN_VIEWPORT_WIDTH`].
#[must_use]
pub fn tool_rail_layout(viewport: Rect) -> ToolRailLayout {
    let narrow = viewport.width() < NARROW_VIEWPORT_WIDTH;
    let rail_edge_left = if narrow {
        RAIL_EDGE_LEFT_NARROW
    } else {
        RAIL_EDGE_LEFT
    };
    let rail_edge_top = if narrow {
        RAIL_EDGE_TOP_NARROW
    } else {
        RAIL_EDGE_TOP
    };
    let rail_left = (viewport.left() + rail_edge_left)
        .min((viewport.right() - RAIL_WIDTH - 8.0).max(viewport.left() + 8.0));
    let rail_top = (viewport.top() + rail_edge_top)
        .min((viewport.bottom() - RAIL_HEIGHT - 8.0).max(viewport.top() + 8.0));
    let rail_rect = Rect::from_min_size(pos2(rail_left, rail_top), vec2(RAIL_WIDTH, RAIL_HEIGHT));

    let zoom_edge_left = if narrow {
        ZOOM_EDGE_LEFT_NARROW
    } else {
        ZOOM_EDGE_LEFT
    };
    let zoom_edge_bottom = if narrow {
        ZOOM_EDGE_BOTTOM_NARROW
    } else {
        ZOOM_EDGE_BOTTOM
    };
    let zoom_left = (viewport.left() + zoom_edge_left)
        .min((viewport.right() - ZOOM_WIDTH - 8.0).max(viewport.left() + 8.0));
    let zoom_top = (viewport.bottom() - zoom_edge_bottom - ZOOM_HEIGHT)
        .max(viewport.top() + 8.0)
        .min((viewport.bottom() - ZOOM_HEIGHT - 4.0).max(viewport.top() + 4.0));
    let zoom_rect = Rect::from_min_size(pos2(zoom_left, zoom_top), vec2(ZOOM_WIDTH, ZOOM_HEIGHT));

    let hint_rect = if viewport.width() >= HINT_MIN_VIEWPORT_WIDTH {
        let max_width = (viewport.width() - HINT_SIDE_RESERVE).clamp(160.0, HINT_MAX_WIDTH);
        let center = pos2(
            viewport.center().x,
            viewport.bottom() - zoom_edge_bottom - HINT_HEIGHT * 0.5,
        );
        Some(Rect::from_center_size(center, vec2(max_width, HINT_HEIGHT)))
    } else {
        None
    };

    ToolRailLayout {
        rail_rect,
        zoom_rect,
        hint_rect,
    }
}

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
// Векторные иконки (24×24 viewBox макета)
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
    Fit,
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

fn paint_tool_icon(painter: &Painter, center: Pos2, icon: ToolIcon, color: Color32, scale: f32) {
    let pt = |x: f32, y: f32| -> Pos2 { center + vec2((x - 12.0) * scale, (y - 12.0) * scale) };
    let stroke = Stroke::new((1.6 * scale).max(0.8), color);
    let polyline =
        |points: &[(f32, f32)]| -> Vec<Pos2> { points.iter().map(|&(x, y)| pt(x, y)).collect() };
    match icon {
        ToolIcon::Cursor => {
            let points = polyline(&[(4.0, 3.0), (11.2, 20.0), (13.6, 13.3), (20.0, 11.0)]);
            painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
        }
        ToolIcon::Move => {
            painter.line(polyline(&[(12.0, 3.0), (12.0, 21.0)]), stroke);
            painter.line(polyline(&[(3.0, 12.0), (21.0, 12.0)]), stroke);
            painter.line(polyline(&[(9.0, 6.0), (12.0, 3.0), (15.0, 6.0)]), stroke);
            painter.line(polyline(&[(9.0, 18.0), (12.0, 21.0), (15.0, 18.0)]), stroke);
            painter.line(polyline(&[(6.0, 9.0), (3.0, 12.0), (6.0, 15.0)]), stroke);
            painter.line(polyline(&[(18.0, 9.0), (21.0, 12.0), (18.0, 15.0)]), stroke);
        }
        ToolIcon::PinPlus => {
            let head = pt(12.0, 10.0);
            painter.circle_stroke(head, 5.2 * scale, stroke);
            painter.line(polyline(&[(8.3, 13.8), (12.0, 21.0), (15.7, 13.8)]), stroke);
            painter.line(polyline(&[(12.0, 7.5), (12.0, 12.5)]), stroke);
            painter.line(polyline(&[(9.5, 10.0), (14.5, 10.0)]), stroke);
        }
        ToolIcon::Route => {
            let mut curve = Vec::with_capacity(17);
            for step in 0..=16 {
                let t = step as f32 / 16.0;
                let u = 1.0 - t;
                let x = u * u * u * 4.0
                    + 3.0 * u * u * t * 9.5
                    + 3.0 * u * t * t * 8.0
                    + t * t * t * 16.0;
                let y = u * u * u * 18.0
                    + 3.0 * u * u * t * 18.0
                    + 3.0 * u * t * t * 6.0
                    + t * t * t * 6.0;
                curve.push(pt(x, y));
            }
            painter.line(curve, stroke);
            painter.line(polyline(&[(13.0, 3.0), (16.5, 6.0), (13.0, 9.0)]), stroke);
        }
        ToolIcon::Note => {
            let outline = polyline(&[
                (6.0, 3.0),
                (15.0, 3.0),
                (19.0, 7.0),
                (19.0, 21.0),
                (6.0, 21.0),
            ]);
            painter.add(egui::Shape::closed_line(outline, stroke));
            painter.line(polyline(&[(15.0, 3.0), (15.0, 8.0), (19.0, 8.0)]), stroke);
            painter.line(polyline(&[(9.0, 12.0), (16.0, 12.0)]), stroke);
            painter.line(polyline(&[(9.0, 16.0), (14.0, 16.0)]), stroke);
        }
        ToolIcon::ImagePlus => {
            let frame = Rect::from_min_max(pt(3.0, 5.0), pt(18.0, 19.0));
            painter.rect_stroke(frame, 2.5 * scale, stroke, StrokeKind::Inside);
            painter.circle_filled(pt(7.5, 10.0), 1.4 * scale, color);
            painter.line(polyline(&[(18.0, 14.0), (13.5, 9.5), (5.0, 18.0)]), stroke);
            painter.line(polyline(&[(19.0, 3.0), (19.0, 9.0)]), stroke);
            painter.line(polyline(&[(16.0, 6.0), (22.0, 6.0)]), stroke);
        }
        ToolIcon::Minus => {
            painter.line(polyline(&[(5.0, 12.0), (19.0, 12.0)]), stroke);
        }
        ToolIcon::Plus => {
            painter.line(polyline(&[(12.0, 5.0), (12.0, 19.0)]), stroke);
            painter.line(polyline(&[(5.0, 12.0), (19.0, 12.0)]), stroke);
        }
        ToolIcon::Fit => {
            painter.line(polyline(&[(8.0, 3.0), (3.0, 3.0), (3.0, 8.0)]), stroke);
            painter.line(polyline(&[(16.0, 3.0), (21.0, 3.0), (21.0, 8.0)]), stroke);
            painter.line(polyline(&[(8.0, 21.0), (3.0, 21.0), (3.0, 16.0)]), stroke);
            painter.line(
                polyline(&[(16.0, 21.0), (21.0, 21.0), (21.0, 16.0)]),
                stroke,
            );
        }
    }
}

// ----------------------------------------------------------------------
// Отрисовка
// ----------------------------------------------------------------------

struct RailButtonState {
    rect: Rect,
    clicked: bool,
    hovered: bool,
}

fn rail_button(
    ui: &mut Ui,
    icon: ToolIcon,
    active: bool,
    tint: Option<Color32>,
) -> RailButtonState {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(RAIL_BUTTON), Sense::click());
    let hovered = response.hovered();
    let keyboard = response.has_focus()
        && ui.input(|input| input.key_pressed(Key::Enter) || input.key_pressed(Key::Space));
    let clicked = response.clicked() || keyboard;
    paint_rail_button(ui.painter(), rect, icon, active, hovered, tint);
    RailButtonState {
        rect,
        clicked,
        hovered,
    }
}

fn paint_rail_button(
    painter: &Painter,
    rect: Rect,
    icon: ToolIcon,
    active: bool,
    hovered: bool,
    tint: Option<Color32>,
) {
    let p = &ATLAS_MASTER;
    if active {
        painter.rect_filled(
            rect.translate(vec2(0.0, 3.0)).expand(1.5),
            RAIL_BUTTON_RADIUS + 1.5,
            Color32::from_rgba_unmultiplied(234, 178, 92, 34),
        );
        painter.rect_filled(rect, RAIL_BUTTON_RADIUS, p.button_primary_top);
        painter.rect_stroke(
            rect,
            RAIL_BUTTON_RADIUS,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 231, 188, 140)),
            StrokeKind::Inside,
        );
        paint_tool_icon(painter, rect.center(), icon, p.accent_ink, 20.0 / 24.0);
        return;
    }
    let (icon_color, hover_bg, hover_stroke) = match tint {
        Some(tint) => (
            if hovered {
                Color32::from_rgb(0xd3, 0xf3, 0xe9)
            } else {
                tint
            },
            hovered.then_some(Color32::from_rgba_unmultiplied(123, 200, 180, 26)),
            hovered.then_some(Color32::from_rgba_unmultiplied(123, 200, 180, 56)),
        ),
        None => (
            if hovered { p.text } else { p.text_2 },
            hovered.then_some(with_alpha(Color32::WHITE, 17)),
            hovered.then_some(p.line),
        ),
    };
    if let Some(fill) = hover_bg {
        painter.rect_filled(rect, RAIL_BUTTON_RADIUS, fill);
    }
    if let Some(stroke_color) = hover_stroke {
        painter.rect_stroke(
            rect,
            RAIL_BUTTON_RADIUS,
            Stroke::new(1.0, stroke_color),
            StrokeKind::Inside,
        );
    }
    paint_tool_icon(painter, rect.center(), icon, icon_color, 20.0 / 24.0);
}

fn zoom_icon_button(ui: &mut Ui, icon: ToolIcon, tooltip: &'static str) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(ZOOM_BUTTON), Sense::click());
    let hovered = response.hovered();
    let focused = response.has_focus();
    let keyboard =
        focused && ui.input(|input| input.key_pressed(Key::Enter) || input.key_pressed(Key::Space));
    let clicked = response.clicked() || keyboard;
    let p = &ATLAS_MASTER;
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, ZOOM_BUTTON_RADIUS, with_alpha(Color32::WHITE, 19));
    }
    let color = if hovered || focused { p.text } else { p.text_2 };
    paint_tool_icon(painter, rect.center(), icon, color, 15.0 / 24.0);
    let _ = response.on_hover_text(tooltip);
    clicked
}

fn zoom_label_button(ui: &mut Ui, zoom: f32) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ZOOM_LABEL_WIDTH, ZOOM_BUTTON), Sense::click());
    let hovered = response.hovered();
    let focused = response.has_focus();
    let keyboard =
        focused && ui.input(|input| input.key_pressed(Key::Enter) || input.key_pressed(Key::Space));
    let clicked = response.clicked() || keyboard;
    let p = &ATLAS_MASTER;
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, ZOOM_BUTTON_RADIUS, with_alpha(Color32::WHITE, 15));
    }
    let label = format!("{}%", (zoom * 100.0).round() as i32);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontRole::MonoBold.font_id(11.5),
        p.text,
    );
    let _ = response.on_hover_text("Сбросить масштаб до 100%");
    clicked
}

fn zoom_fit_button(ui: &mut Ui) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(vec2(FIT_BUTTON_WIDTH, ZOOM_BUTTON), Sense::click());
    let hovered = response.hovered();
    let focused = response.has_focus();
    let keyboard =
        focused && ui.input(|input| input.key_pressed(Key::Enter) || input.key_pressed(Key::Space));
    let clicked = response.clicked() || keyboard;
    let p = &ATLAS_MASTER;
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, ZOOM_BUTTON_RADIUS, with_alpha(Color32::WHITE, 18));
    }
    let color = if hovered || focused { p.text } else { p.text_2 };
    let galley = painter.layout_no_wrap(
        "Вписать".to_owned(),
        FontRole::SansBold.font_id(11.5),
        color,
    );
    let text_size = galley.size();
    let total = 15.0 + 6.0 + text_size.x;
    let start_x = rect.center().x - total * 0.5;
    paint_tool_icon(
        painter,
        pos2(start_x + 7.5, rect.center().y),
        ToolIcon::Fit,
        color,
        15.0 / 24.0,
    );
    painter.galley(
        pos2(start_x + 21.0, rect.center().y - text_size.y * 0.5),
        galley,
        color,
    );
    let _ = response.on_hover_text("Показать весь атлас (F)");
    clicked
}

fn draw_tooltip(
    ctx: &Context,
    bounds: Rect,
    layout: &ToolRailLayout,
    hovered: Option<(usize, f32)>,
) {
    let Some((index, center_y)) = hovered else {
        return;
    };
    let p = &ATLAS_MASTER;
    let (label, shortcut) = if index < TOOL_BUTTONS.len() {
        let button = &TOOL_BUTTONS[index];
        (button.label, button.shortcut)
    } else {
        (ADD_IMAGE_LABEL, "")
    };
    let right_x = layout.rail_rect.right() + TOOLTIP_GAP;
    let place_left = right_x + 250.0 > bounds.right() - 8.0;
    let area = Id::unique("gridmap_tool_tip");
    let tip = if place_left {
        egui::Area::new(area)
            .order(Order::Tooltip)
            .movable(false)
            .interactable(false)
            .constrain(false)
            .pivot(Align2::RIGHT_CENTER)
            .fixed_pos(pos2(layout.rail_rect.left() - TOOLTIP_GAP, center_y))
    } else {
        egui::Area::new(area)
            .order(Order::Tooltip)
            .movable(false)
            .interactable(false)
            .constrain(false)
            .pivot(Align2::LEFT_CENTER)
            .fixed_pos(pos2(right_x, center_y))
    };
    tip.show(ctx, |ui| {
        Frame::new()
            .fill(Color32::from_rgb(0x0c, 0x10, 0x0d))
            .stroke(Stroke::new(1.0, p.line_strong))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(11, 7))
            .shadow(Shadow {
                offset: [0, 8],
                blur: 20,
                spread: 0,
                color: Color32::from_black_alpha(130),
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                    ui.label(
                        RichText::new(label)
                            .font(FontRole::SansBold.font_id(12.0))
                            .color(p.text),
                    );
                    if !shortcut.is_empty() {
                        Frame::new()
                            .fill(p.panel_3)
                            .stroke(Stroke::new(1.0, p.line_strong))
                            .corner_radius(CornerRadius::same(5))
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
    });
}

fn draw_hint(
    ctx: &Context,
    viewport: Rect,
    layout: &ToolRailLayout,
    tab: &AtlasTab,
    state: &CanvasState,
) {
    let Some(hint_rect) = layout.hint_rect else {
        return;
    };
    let p = &ATLAS_MASTER;
    let has_anchors = tab
        .project
        .locations
        .iter()
        .any(|location| !location.anchors.is_empty());
    let text_value = hint_text(tab.tool, state.draft.is_some(), has_anchors);
    let style = text::TextStyle::new(FontRole::Sans, 11.5, 1.35, 0.0, false);
    let max_text_width = (hint_rect.width()
        - HINT_PADDING_LEFT
        - HINT_ICON_SIZE
        - HINT_ICON_GAP
        - HINT_PADDING_RIGHT)
        .max(40.0);
    let galley = text::layout_text(
        ctx,
        text_value,
        style,
        1.0,
        p.text_2,
        TextWrap::clamped(max_text_width, 1),
    );
    let width =
        (HINT_PADDING_LEFT + HINT_ICON_SIZE + HINT_ICON_GAP + galley.size().x + HINT_PADDING_RIGHT)
            .min(hint_rect.width());
    let height = HINT_HEIGHT.max(galley.size().y + 14.0);
    let bottom_offset = if viewport.width() < NARROW_VIEWPORT_WIDTH {
        ZOOM_EDGE_BOTTOM_NARROW
    } else {
        ZOOM_EDGE_BOTTOM
    };
    let center = pos2(
        hint_rect.center().x,
        viewport.bottom() - bottom_offset - height * 0.5,
    );
    let rect = Rect::from_center_size(center, vec2(width, height));
    let painter = ctx.layer_painter(egui::LayerId::new(
        Order::Foreground,
        Id::unique("gridmap_hint_pill"),
    ));
    painter.rect_filled(
        rect.translate(vec2(0.0, 5.0)).expand(5.0),
        16.0,
        Color32::from_rgba_unmultiplied(0, 0, 0, 30),
    );
    painter.rect_filled(rect, 12.0, Color32::from_rgba_unmultiplied(16, 21, 16, 224));
    painter.rect_stroke(rect, 12.0, Stroke::new(1.0, p.line), StrokeKind::Inside);
    let icon_center = pos2(
        rect.left() + HINT_PADDING_LEFT + HINT_ICON_SIZE * 0.5,
        rect.center().y,
    );
    paint_tool_icon(
        &painter,
        icon_center,
        ToolIcon::for_tool(tab.tool),
        p.accent,
        HINT_ICON_SIZE / 24.0,
    );
    let text_pos = pos2(
        rect.left() + HINT_PADDING_LEFT + HINT_ICON_SIZE + HINT_ICON_GAP,
        rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(text_pos, galley, p.text_2);
}

/// Рисует призрак точки привязки (инструмент `P`) в экранных координатах.
///
/// Единственный владелец отрисовки призрака: `show_tool_rail` вызывает эту
/// функцию на слое `Order::Middle` (поверх полотна, под плавающими панелями),
/// когда `state.ghost` равен `Some`. Отдельный вызов из `App` не требуется;
/// `render_canvas` призрак не рисует (в `CanvasOverlay` нет поля `ghost`).
pub fn paint_anchor_ghost(painter: &Painter, viewport: Rect, camera: Camera, ghost: &AnchorGhost) {
    let p = &ATLAS_MASTER;
    let screen = camera.world_to_screen(ghost.world);
    let center = pos2(viewport.min.x + screen[0], viewport.min.y + screen[1]);
    let zoom = camera.zoom.clamp(0.35, 2.2);
    let radius = 14.0 * zoom;
    painter.circle_filled(center, radius + 9.0 * zoom, p.pin_ghost_halo);
    painter.circle_filled(center, radius, p.pin_ghost_bg);
    painter.circle_stroke(center, radius, Stroke::new(1.5 * zoom, p.pin_ghost_border));
    let mut ring = Vec::with_capacity(25);
    for step in 0..=24 {
        let angle = step as f32 / 24.0 * std::f32::consts::TAU;
        ring.push(center + vec2(angle.cos(), angle.sin()) * (radius + 4.0 * zoom));
    }
    painter.extend(egui::Shape::dashed_line(
        &ring,
        Stroke::new(1.2 * zoom, p.pin_ghost_border),
        3.0 * zoom,
        4.0 * zoom,
    ));
    let arm = 4.5 * zoom;
    let stroke = Stroke::new(1.6 * zoom, p.pin_ghost_plus);
    painter.line_segment([center + vec2(-arm, 0.0), center + vec2(arm, 0.0)], stroke);
    painter.line_segment([center + vec2(0.0, -arm), center + vec2(0.0, arm)], stroke);
}

/// Рисует плавающую панель инструментов, блок масштаба и подсказку полотна.
///
/// Вызывается после `render_canvas`/`show_inline_editor`/`show_context_menu`.
/// Возвращает флаги для `App`: перерисовка при смене инструмента/камеры,
/// `add_image_requested` по кнопке «Добавить изображение».
pub fn show_tool_rail(
    ctx: &Context,
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    viewport: Rect,
) -> InputOutcome {
    let mut outcome = InputOutcome::default();
    if viewport.width() <= 0.0 || viewport.height() <= 0.0 {
        return outcome;
    }
    let layout = tool_rail_layout(viewport);
    let bounds = ctx.content_rect();
    let narrow = viewport.width() < NARROW_VIEWPORT_WIDTH;
    let interactive = state.pending_delete.is_none();
    let p = &ATLAS_MASTER;
    let mut hovered_button: Option<(usize, f32)> = None;

    // Призрак точки привязки рисуется на среднем слое: поверх полотна, но под
    // плавающими панелями. Владелец отрисовки призрака — этот модуль
    // (`paint_anchor_ghost` + `show_tool_rail`); App вызывает только show_tool_rail.
    if let Some(ghost) = &state.ghost {
        let painter = ctx.layer_painter(egui::LayerId::new(
            Order::Middle,
            Id::unique("gridmap_anchor_ghost"),
        ));
        paint_anchor_ghost(&painter, viewport, tab.camera, ghost);
    }

    let rail_area = egui::Area::new(Id::unique("gridmap_tool_rail"))
        .order(Order::Foreground)
        .fixed_pos(layout.rail_rect.min)
        .movable(false)
        .interactable(true)
        .constrain(false);
    rail_area.show(ctx, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        Frame::new()
            .fill(Color32::from_rgba_unmultiplied(20, 25, 20, 236))
            .stroke(Stroke::new(1.0, p.line))
            .corner_radius(CornerRadius::same(RAIL_RADIUS))
            .inner_margin(Margin::same(RAIL_PADDING as i8))
            .shadow(Shadow {
                offset: [0, 16],
                blur: 34,
                spread: 0,
                color: Color32::from_black_alpha(135),
            })
            .show(ui, |ui| {
                ui.set_min_width(RAIL_BUTTON);
                ui.set_max_width(RAIL_BUTTON);
                for (index, button) in TOOL_BUTTONS.iter().enumerate() {
                    if index > 0 {
                        ui.add_space(RAIL_GAP);
                    }
                    let active = tab.tool == button.tool;
                    let state_button =
                        rail_button(ui, ToolIcon::for_tool(button.tool), active, None);
                    if interactive && state_button.hovered && !narrow {
                        hovered_button = Some((index, state_button.rect.center().y));
                    }
                    if interactive && state_button.clicked && set_tool(tab, state, button.tool) {
                        outcome.repaint = true;
                    }
                }
                ui.add_space(RAIL_GAP);
                let (separator, _) = ui
                    .allocate_exact_size(vec2(RAIL_BUTTON, RAIL_SEPARATOR_HEIGHT), Sense::hover());
                let y = separator.center().y;
                ui.painter().line_segment(
                    [
                        pos2(separator.left() + RAIL_PADDING, y),
                        pos2(separator.right() - RAIL_PADDING, y),
                    ],
                    Stroke::new(1.0, p.line),
                );
                ui.add_space(RAIL_GAP);
                let add_image = rail_button(
                    ui,
                    ToolIcon::ImagePlus,
                    false,
                    Some(Color32::from_rgb(0xa7, 0xd9, 0xcb)),
                );
                if interactive && add_image.hovered && !narrow {
                    hovered_button = Some((TOOL_BUTTONS.len(), add_image.rect.center().y));
                }
                if interactive && add_image.clicked {
                    outcome.add_image_requested = true;
                    outcome.repaint = true;
                }
            });
    });

    let zoom_area = egui::Area::new(Id::unique("gridmap_zoom_controls"))
        .order(Order::Foreground)
        .fixed_pos(layout.zoom_rect.min)
        .movable(false)
        .interactable(true)
        .constrain(false);
    zoom_area.show(ctx, |ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
        Frame::new()
            .fill(Color32::from_rgba_unmultiplied(20, 25, 20, 236))
            .stroke(Stroke::new(1.0, p.line))
            .corner_radius(CornerRadius::same(ZOOM_RADIUS))
            .inner_margin(Margin::symmetric(ZOOM_PADDING as i8, 0))
            .shadow(Shadow {
                offset: [0, 10],
                blur: 26,
                spread: 0,
                color: Color32::from_black_alpha(115),
            })
            .show(ui, |ui| {
                let inner_width = ZOOM_WIDTH - 2.0 * ZOOM_PADDING;
                ui.allocate_ui_with_layout(
                    vec2(inner_width, ZOOM_HEIGHT),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                        let zoom_out_clicked =
                            zoom_icon_button(ui, ToolIcon::Minus, "Уменьшить масштаб");
                        if interactive
                            && zoom_out_clicked
                            && zoom_by(tab, viewport, 1.0 / ZOOM_BUTTON_FACTOR)
                        {
                            outcome.repaint = true;
                        }
                        let zoom_reset_clicked = zoom_label_button(ui, tab.camera.zoom);
                        if interactive && zoom_reset_clicked && reset_zoom_100(tab, viewport) {
                            outcome.repaint = true;
                        }
                        let zoom_in_clicked =
                            zoom_icon_button(ui, ToolIcon::Plus, "Увеличить масштаб");
                        if interactive
                            && zoom_in_clicked
                            && zoom_by(tab, viewport, ZOOM_BUTTON_FACTOR)
                        {
                            outcome.repaint = true;
                        }
                        let (separator, _) = ui.allocate_exact_size(
                            vec2(ZOOM_SEPARATOR_WIDTH, ZOOM_BUTTON),
                            Sense::hover(),
                        );
                        let x = separator.center().x;
                        ui.painter().line_segment(
                            [
                                pos2(x, separator.center().y - 9.0),
                                pos2(x, separator.center().y + 9.0),
                            ],
                            Stroke::new(1.0, p.line),
                        );
                        let fit_clicked = zoom_fit_button(ui);
                        if interactive && fit_clicked && fit_atlas(tab, viewport) {
                            outcome.repaint = true;
                        }
                    },
                );
            });
    });

    draw_tooltip(ctx, bounds, &layout, hovered_button);
    draw_hint(ctx, viewport, &layout, tab, state);

    outcome
}
