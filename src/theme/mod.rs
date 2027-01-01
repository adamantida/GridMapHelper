//! Палитра, плотность интерфейса и шрифты.
//!
//! Владелец визуальных токенов «Атласа Мастера»: [`palette`] хранит цвета,
//! размеры инспектора, радиусы и метрики полотна, [`fonts`] встраивает
//! OFL-шрифты (Inter, PT Serif, JetBrains Mono). Приложение вызывает
//! [`apply`] один раз при создании контекста egui.

pub mod fonts;
pub mod palette;

pub use fonts::{
    FAMILIES, FAMILY_MONO, FAMILY_MONO_BOLD, FAMILY_SANS, FAMILY_SANS_BOLD, FAMILY_SANS_MEDIUM,
    FAMILY_SERIF, FAMILY_SERIF_BOLD, FontRole, INTER_MEDIUM, INTER_REGULAR, INTER_SEMIBOLD,
    JETBRAINS_MONO_BOLD, JETBRAINS_MONO_REGULAR, KEY_MONO, KEY_MONO_BOLD, KEY_SANS, KEY_SANS_BOLD,
    KEY_SANS_MEDIUM, KEY_SERIF, KEY_SERIF_BOLD, PT_SERIF_BOLD, PT_SERIF_REGULAR,
    build_font_definitions, install_fonts,
};
pub use palette::{
    ANCHOR_DOT_RADIUS, ANCHOR_RADIUS, ATLAS_MASTER, BODY_SIZE_MAX, BODY_SIZE_MIN, BUTTON_HEIGHT,
    CONTROL_RADIUS, DENSE_ROW_HEIGHT, DOT_GRID_SPACING, FIELD_HEIGHT, FLOATING_RADIUS,
    FRAME_MEDIA_RADIUS, FRAME_RADIUS, GROUP_COLORS, GROUP_FRAME_PAD, GROUP_FRAME_RADIUS,
    HEADING_SIZE, INSPECTOR_BOTTOM_PADDING, INSPECTOR_NARROW_BREAKPOINT, INSPECTOR_SIDE_PADDING,
    INSPECTOR_SIDE_PADDING_NARROW, INSPECTOR_TOP_PADDING, INSPECTOR_WIDTH, INSPECTOR_WIDTH_NARROW,
    InspectorDensity, LEDGER_HEIGHT, NOTE_RADIUS, NoteColors, NoteToneMeta, PANEL_RADIUS,
    PLAQUE_RADIUS, Palette, PathColors, RESIZE_HANDLE_RADIUS, SECTION_GAP, SECTION_HEAD_GAP,
    SECTION_PADDING_TOP, STATUS_PILL_RADIUS, StatusColors, StatusKind, WAYPOINT_RADIUS, group_base,
    group_border, group_bright, group_soft, note_colors, note_meta, palette, path_colors,
    status_colors, with_alpha,
};

/// Применяет тему «Атлас Мастера»: тёмные визуалы egui из палитры и встроенные шрифты.
///
/// Вызывается при создании приложения (в `App::new`/`CreationContext`).
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals(dark_visuals());
    fonts::install_fonts(ctx);
}

/// Тёмные визуалы egui, собранные из палитры «Атласа Мастера».
///
/// Используется для стандартных виджетов (поля ввода, кнопки, меню), чтобы
/// они совпадали с кастомной отрисовкой полотна и инспектора: плоские
/// поверхности, тонкие линии, латунный акцент только для активного состояния
/// и фокус-кольца. Бегунок скроллбара egui берёт цвета из
/// `widgets.inactive/hovered/active.bg_fill`, дорожка — из `extreme_bg_color`.
pub fn dark_visuals() -> egui::Visuals {
    let p = &palette::ATLAS_MASTER;
    let control_radius = egui::CornerRadius::same(palette::CONTROL_RADIUS as u8);
    let panel_radius = egui::CornerRadius::same(palette::PANEL_RADIUS as u8);
    let floating_radius = egui::CornerRadius::same(palette::FLOATING_RADIUS as u8);
    let floating_shadow = egui::Shadow {
        offset: [0, 6],
        blur: 16,
        spread: 0,
        color: p.floating_shadow,
    };

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.panel_2;
    visuals.window_stroke = egui::Stroke::new(1.0, p.line);
    visuals.window_corner_radius = floating_radius;
    visuals.window_shadow = floating_shadow;
    visuals.window_highlight_topmost = false;
    visuals.menu_corner_radius = panel_radius;
    visuals.popup_shadow = floating_shadow;
    visuals.extreme_bg_color = p.input_bg;
    visuals.text_edit_bg_color = Some(p.input_bg);
    visuals.faint_bg_color = p.panel_2;
    visuals.override_text_color = Some(p.text);
    visuals.hyperlink_color = p.accent;
    visuals.warn_fg_color = p.accent_bright;
    visuals.error_fg_color = p.danger;
    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = egui::Stroke::new(1.0, p.text_selection);

    visuals.widgets.noninteractive.bg_fill = p.panel;
    visuals.widgets.noninteractive.weak_bg_fill = p.panel;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, p.line);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, p.text_2);
    visuals.widgets.noninteractive.corner_radius = control_radius;
    visuals.widgets.noninteractive.expansion = 0.0;

    visuals.widgets.inactive.bg_fill = p.panel_2;
    visuals.widgets.inactive.weak_bg_fill = p.panel_2;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, p.line);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, p.text);
    visuals.widgets.inactive.corner_radius = control_radius;
    visuals.widgets.inactive.expansion = 0.0;

    visuals.widgets.hovered.bg_fill = p.panel_3;
    visuals.widgets.hovered.weak_bg_fill = p.panel_3;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, p.line_strong);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, p.text);
    visuals.widgets.hovered.corner_radius = control_radius;
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = p.accent;
    visuals.widgets.active.weak_bg_fill = p.accent;
    // egui использует `active` и для клавиатурного фокуса, поэтому здесь
    // внешнее кольцо 2 px `focus_ring` (в `Visuals` нет отдельного поля фокуса).
    visuals.widgets.active.bg_stroke = egui::Stroke::new(2.0, p.focus_ring);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, p.accent_ink);
    visuals.widgets.active.corner_radius = control_radius;
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = p.panel_3;
    visuals.widgets.open.weak_bg_fill = p.panel_3;
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0, p.line_strong);
    visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0, p.text);
    visuals.widgets.open.corner_radius = control_radius;
    visuals.widgets.open.expansion = 0.0;

    visuals
}

#[cfg(test)]
mod tests;
