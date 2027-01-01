//! Модульные тесты темы: токены плотности, целевая палитра, контраст, группы,
//! тона заметок, метрики полотна и шрифты Inter / PT Serif / JetBrains Mono.

use std::collections::HashSet;
use std::path::Path;

use egui::{Color32, Context, FontFamily, Pos2, RawInput, Rect, vec2};

use super::*;
use crate::model::{GroupColor, NoteTone, PathKind};

const ALL_GROUP_COLORS: [GroupColor; 6] = [
    GroupColor::Gold,
    GroupColor::Mint,
    GroupColor::Rose,
    GroupColor::Sky,
    GroupColor::Violet,
    GroupColor::Slate,
];

fn screen_input() -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
        ..Default::default()
    }
}

/// Runs one headless pass and marks its texture delta as handled: egui 0.38
/// panics in `TexturesDelta::drop` when a `FullOutput` is dropped unrendered.
fn run_ui_cleared<R>(ctx: &Context, input: RawInput, mut run: impl FnMut(&mut egui::Ui) -> R) -> R {
    let mut result = None;
    let mut output = ctx.run_ui(input, |ui| {
        result = Some(run(ui));
    });
    output.textures_delta.clear();
    result.expect("run_ui must invoke the closure exactly once")
}

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb(
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
    )
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn srgb_to_linear(channel: u8) -> f32 {
    let c = f32::from(channel) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG relative luminance of an opaque sRGB color.
fn relative_luminance(color: Color32) -> f32 {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    assert_eq!(a, 255, "relative luminance expects an opaque color");
    0.2126 * srgb_to_linear(r) + 0.7152 * srgb_to_linear(g) + 0.0722 * srgb_to_linear(b)
}

/// Composites a possibly translucent foreground over an opaque background.
fn composite(fg: Color32, bg: Color32) -> Color32 {
    let [fr, fg_c, fb, fa] = fg.to_srgba_unmultiplied();
    let [br, bg_g, bb, ba] = bg.to_srgba_unmultiplied();
    assert_eq!(ba, 255, "composite background must be opaque");
    let a = f32::from(fa) / 255.0;
    let mix = |f: u8, b: u8| ((f32::from(f) * a) + (f32::from(b) * (1.0 - a))).round() as u8;
    Color32::from_rgb(mix(fr, br), mix(fg_c, bg_g), mix(fb, bb))
}

/// WCAG 2.x contrast ratio between foreground (composited over `bg`) and `bg`.
fn contrast_ratio(fg: Color32, bg: Color32) -> f32 {
    let fg = composite(fg, bg);
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
}

fn assert_contrast(fg: Color32, bg: Color32, minimum: f32, label: &str) {
    let ratio = contrast_ratio(fg, bg);
    assert!(
        ratio >= minimum,
        "{label}: contrast {ratio:.2}:1 is below {minimum:.1}:1"
    );
}

#[test]
fn inspector_density_tokens_match_the_contract() {
    assert_eq!(INSPECTOR_WIDTH, 360.0);
    assert_eq!(INSPECTOR_WIDTH_NARROW, 320.0);
    assert_eq!(INSPECTOR_NARROW_BREAKPOINT, 1280.0);
    assert_eq!(INSPECTOR_SIDE_PADDING, 16.0);
    assert_eq!(INSPECTOR_SIDE_PADDING_NARROW, 14.0);
    assert_eq!(INSPECTOR_TOP_PADDING, 16.0);
    assert_eq!(INSPECTOR_BOTTOM_PADDING, 24.0);
    assert_eq!(SECTION_GAP, 16.0);
    assert_eq!(SECTION_PADDING_TOP, 12.0);
    assert_eq!(SECTION_HEAD_GAP, 8.0);
    assert_eq!(FIELD_HEIGHT, 32.0);
    assert_eq!(BUTTON_HEIGHT, 32.0);
    assert_eq!(DENSE_ROW_HEIGHT, 32.0);
    assert_eq!(LEDGER_HEIGHT, 32.0);
    assert_eq!(HEADING_SIZE, 17.0);
    assert_eq!(BODY_SIZE_MIN, 11.5);
    assert_eq!(BODY_SIZE_MAX, 12.5);
    let (body_min, body_max) = (BODY_SIZE_MIN, BODY_SIZE_MAX);
    assert!(body_min >= 11.5 && body_max <= 12.5);

    let wide = InspectorDensity::WIDE;
    assert_eq!(wide.width, 360.0);
    assert_eq!(wide.side_padding, 16.0);
    assert_eq!(wide.top_padding, 16.0);
    assert_eq!(wide.bottom_padding, 24.0);
    assert_eq!(wide.section_gap, 16.0);
    assert_eq!(wide.section_padding_top, 12.0);
    assert_eq!(wide.section_head_gap, 8.0);
    assert_eq!(wide.field_height, 32.0);
    assert_eq!(wide.button_height, 32.0);
    assert_eq!(wide.dense_row_height, 32.0);
    assert_eq!(wide.ledger_height, 32.0);
    assert_eq!(wide.heading_size, 17.0);
    assert_eq!(wide.body_size, 12.5);
    assert_eq!(wide.small_size, 11.5);

    let narrow = InspectorDensity::NARROW;
    assert_eq!(narrow.width, 320.0);
    assert_eq!(narrow.side_padding, 14.0);
    assert_eq!(narrow.top_padding, INSPECTOR_TOP_PADDING);
    assert_eq!(narrow.bottom_padding, INSPECTOR_BOTTOM_PADDING);
    assert_eq!(narrow.section_gap, SECTION_GAP);
    assert_eq!(narrow.section_head_gap, SECTION_HEAD_GAP);
    assert_eq!(narrow.field_height, FIELD_HEIGHT);
    assert_eq!(narrow.button_height, BUTTON_HEIGHT);
    assert_eq!(narrow.dense_row_height, DENSE_ROW_HEIGHT);
    assert_eq!(narrow.ledger_height, LEDGER_HEIGHT);
    assert_eq!(narrow.heading_size, HEADING_SIZE);

    assert_eq!(InspectorDensity::default(), InspectorDensity::WIDE);
    assert_eq!(
        InspectorDensity::for_window_width(1280.0),
        InspectorDensity::NARROW
    );
    assert_eq!(
        InspectorDensity::for_window_width(1280.1),
        InspectorDensity::WIDE
    );
    assert_eq!(
        InspectorDensity::for_window_width(1440.0),
        InspectorDensity::WIDE
    );
    assert_eq!(
        InspectorDensity::for_window_width(1100.0),
        InspectorDensity::NARROW
    );
}

#[test]
fn palette_is_dark_and_exposes_canvas_metrics() {
    assert_eq!(palette(), &ATLAS_MASTER);
    assert_eq!(Palette::default(), ATLAS_MASTER);
    assert_eq!(ATLAS_MASTER.bg, rgb(0x0F1012));
    assert_eq!(ATLAS_MASTER.panel, rgb(0x151618));
    assert_eq!(ATLAS_MASTER.accent, rgb(0xC9A15A));
    assert_eq!(ATLAS_MASTER.text, rgb(0xECEEF1));
    assert_eq!(ATLAS_MASTER.bg.a(), 255);
    assert!(ATLAS_MASTER.bg.r() < 64 && ATLAS_MASTER.bg.g() < 64 && ATLAS_MASTER.bg.b() < 64);
    assert_eq!(ATLAS_MASTER.viewport.a(), 255);
    // The strict theme is neutral graphite: no green undercurrent.
    let channels = [
        ATLAS_MASTER.panel.r(),
        ATLAS_MASTER.panel.g(),
        ATLAS_MASTER.panel.b(),
    ];
    let spread = *channels.iter().max().unwrap() - *channels.iter().min().unwrap();
    assert!(
        spread <= 4,
        "panel should stay neutral graphite, channels {channels:?}"
    );

    assert_eq!(FRAME_RADIUS, 8.0);
    assert_eq!(FRAME_MEDIA_RADIUS, 4.0);
    assert_eq!(PLAQUE_RADIUS, 6.0);
    assert_eq!(NOTE_RADIUS, 6.0);
    assert_eq!(ANCHOR_RADIUS, 10.0);
    assert_eq!(ANCHOR_DOT_RADIUS, 3.0);
    assert_eq!(RESIZE_HANDLE_RADIUS, 12.0);
    assert_eq!(WAYPOINT_RADIUS, 5.0);
    assert_eq!(GROUP_FRAME_PAD, 8.0);
    assert_eq!(GROUP_FRAME_RADIUS, 10.0);
    assert_eq!(DOT_GRID_SPACING, 28.0);

    assert_eq!(CONTROL_RADIUS, 4.0);
    assert_eq!(PANEL_RADIUS, 6.0);
    assert_eq!(FLOATING_RADIUS, 8.0);
    assert_eq!(STATUS_PILL_RADIUS, 10.0);
}

#[test]
fn palette_matches_target_hex_and_alpha_values() {
    let p = &ATLAS_MASTER;

    // Surfaces.
    assert_eq!(p.bg, rgb(0x0F1012), "bg");
    assert_eq!(p.bg_2, rgb(0x131416), "bg_2");
    assert_eq!(p.panel, rgb(0x151618), "panel");
    assert_eq!(p.panel_2, rgb(0x1A1B1E), "panel_2");
    assert_eq!(p.panel_3, rgb(0x202226), "panel_3");
    assert_eq!(p.chrome, rgb(0x121315), "chrome");
    assert_eq!(p.viewport, rgb(0x0E0F11), "viewport");
    assert_eq!(p.input_bg, rgb(0x101113), "input_bg");
    assert_eq!(p.input_bg_focus, rgb(0x0D0E10), "input_bg_focus");
    assert_eq!(
        p.input_bg_readonly,
        rgba(255, 255, 255, 8),
        "input_bg_readonly"
    );
    assert_eq!(p.surface_hover, rgba(255, 255, 255, 13), "surface_hover");
    assert_eq!(p.surface_selected, rgb(0x22252A), "surface_selected");
    assert_eq!(p.scrim, rgba(0, 0, 0, 140), "scrim");
    assert_eq!(p.floating_shadow, rgba(0, 0, 0, 89), "floating_shadow");
    assert_eq!(p.window_close_hover, rgb(0xC42B1C), "window_close_hover");

    // Lines and text.
    assert_eq!(p.line, rgba(255, 255, 255, 20), "line");
    assert_eq!(p.line_strong, rgba(255, 255, 255, 38), "line_strong");
    assert_eq!(p.line_soft, rgba(255, 255, 255, 11), "line_soft");
    assert_eq!(p.text, rgb(0xECEEF1), "text");
    assert_eq!(p.text_2, rgb(0xB3B7BE), "text_2");
    assert_eq!(p.muted, rgb(0x858A93), "muted");
    assert_eq!(p.faint, rgb(0x666C76), "faint");
    assert_eq!(p.text_placeholder, rgb(0x7A808A), "text_placeholder");
    assert_eq!(p.text_selection, rgb(0xF5F6F8), "text_selection");

    // Accent, status, danger.
    assert_eq!(p.accent, rgb(0xC9A15A), "accent");
    assert_eq!(p.accent_bright, rgb(0xE3C07F), "accent_bright");
    assert_eq!(p.accent_pressed, rgb(0xB98F4E), "accent_pressed");
    assert_eq!(p.accent_soft, rgba(201, 161, 90, 36), "accent_soft");
    assert_eq!(p.accent_ink, rgb(0x1A1408), "accent_ink");
    assert_eq!(p.accent_border, rgba(201, 161, 90, 92), "accent_border");
    assert_eq!(
        p.accent_border_strong,
        rgba(201, 161, 90, 153),
        "accent_border_strong"
    );
    assert_eq!(p.focus_ring, rgba(201, 161, 90, 217), "focus_ring");
    assert_eq!(
        p.input_focus_ring,
        rgba(201, 161, 90, 77),
        "input_focus_ring"
    );

    assert_eq!(p.saved_text, rgb(0xA9CDBF), "saved_text");
    assert_eq!(p.saved_dot, rgb(0x7FB3A6), "saved_dot");
    assert_eq!(p.saved_bg, rgba(127, 179, 166, 26), "saved_bg");
    assert_eq!(p.saved_border, rgba(127, 179, 166, 71), "saved_border");
    assert_eq!(p.dirty_text, rgb(0xDCC08A), "dirty_text");
    assert_eq!(p.dirty_dot, rgb(0xC9A15A), "dirty_dot");
    assert_eq!(p.dirty_bg, rgba(201, 161, 90, 26), "dirty_bg");
    assert_eq!(p.dirty_border, rgba(201, 161, 90, 77), "dirty_border");
    assert_eq!(p.danger, rgb(0xE07A6E), "danger");
    assert_eq!(p.danger_text, rgb(0xF0A49A), "danger_text");
    assert_eq!(p.danger_hover, rgb(0xF6B8AE), "danger_hover");
    assert_eq!(p.danger_soft, rgba(224, 122, 110, 31), "danger_soft");
    assert_eq!(p.danger_border, rgba(224, 122, 110, 89), "danger_border");

    // Canvas frame, plaque, selection.
    assert_eq!(p.dot_grid, rgba(255, 255, 255, 14), "dot_grid");
    assert_eq!(p.frame_bg, rgb(0x151618), "frame_bg");
    assert_eq!(p.frame_media_bg, rgb(0x1A1B1E), "frame_media_bg");
    assert_eq!(p.frame_media_ring, rgba(0, 0, 0, 89), "frame_media_ring");
    assert_eq!(p.frame_border, rgba(255, 255, 255, 31), "frame_border");
    assert_eq!(
        p.frame_border_hover,
        rgba(255, 255, 255, 61),
        "frame_border_hover"
    );
    assert_eq!(
        p.frame_border_selected,
        rgb(0xC9A15A),
        "frame_border_selected"
    );
    assert_eq!(
        p.frame_selected_ring,
        rgba(201, 161, 90, 56),
        "frame_selected_ring"
    );
    assert_eq!(p.plaque_bg, rgb(0x18191C), "plaque_bg");
    assert_eq!(p.plaque_border, rgba(255, 255, 255, 20), "plaque_border");
    assert_eq!(p.plaque_title, rgb(0xF0F1F3), "plaque_title");
    assert_eq!(p.plaque_desc, rgb(0x9DA2AA), "plaque_desc");
    assert_eq!(p.selection_border, rgb(0xC9A15A), "selection_border");
    assert_eq!(p.selection_fill, rgba(201, 161, 90, 26), "selection_fill");
    assert_eq!(p.selection_ring_dark, rgb(0x0E0F11), "selection_ring_dark");
    assert_eq!(p.multi_select_border, rgb(0xC9A15A), "multi_select_border");
    assert_eq!(
        p.multi_select_fill,
        rgba(201, 161, 90, 20),
        "multi_select_fill"
    );
    assert_eq!(p.marquee_border, rgb(0xC9A15A), "marquee_border");
    assert_eq!(p.marquee_fill, rgba(201, 161, 90, 26), "marquee_fill");

    // Anchors, ghost, resize handle, waypoints.
    assert_eq!(p.anchor_bg, rgb(0x101113), "anchor_bg");
    assert_eq!(p.anchor_border, rgba(255, 255, 255, 140), "anchor_border");
    assert_eq!(p.anchor_dot, rgb(0xC9A15A), "anchor_dot");
    assert_eq!(p.anchor_hover_bg, rgba(201, 161, 90, 36), "anchor_hover_bg");
    assert_eq!(p.anchor_hover_border, rgb(0xE3C07F), "anchor_hover_border");
    assert_eq!(p.anchor_hover_dot, rgb(0xE3C07F), "anchor_hover_dot");
    assert_eq!(p.anchor_selected_bg, rgb(0xC9A15A), "anchor_selected_bg");
    assert_eq!(
        p.anchor_selected_border,
        rgb(0xC9A15A),
        "anchor_selected_border"
    );
    assert_eq!(
        p.anchor_selected_ring_outer,
        rgb(0x0E0F11),
        "anchor_selected_ring_outer"
    );
    assert_eq!(p.anchor_selected_dot, rgb(0x1A1408), "anchor_selected_dot");
    assert_eq!(p.pin_ghost_border, rgb(0xE3C07F), "pin_ghost_border");
    assert_eq!(p.pin_ghost_bg, rgba(16, 17, 19, 191), "pin_ghost_bg");
    assert_eq!(p.pin_ghost_plus, rgb(0xE3C07F), "pin_ghost_plus");
    assert_eq!(p.resize_bg, rgb(0xC9A15A), "resize_bg");
    assert_eq!(p.resize_bg_hover, rgb(0xE3C07F), "resize_bg_hover");
    assert_eq!(p.resize_border, rgb(0x1A1408), "resize_border");
    assert_eq!(p.waypoint_bg, rgb(0x101113), "waypoint_bg");
    assert_eq!(p.waypoint_border, rgb(0xE3C07F), "waypoint_border");
    assert_eq!(p.waypoint_dot, rgb(0xE3C07F), "waypoint_dot");

    // Paths and labels.
    assert_eq!(p.road, rgb(0xC9A15A), "road");
    assert_eq!(p.road_bright, rgb(0xE3C07F), "road_bright");
    assert_eq!(p.trail, rgb(0xC98A63), "trail");
    assert_eq!(p.trail_bright, rgb(0xE5B195), "trail_bright");
    assert_eq!(p.secret, rgb(0x7FB3A6), "secret");
    assert_eq!(p.secret_bright, rgb(0xB1D9CF), "secret_bright");
    assert_eq!(p.path_casing, rgba(9, 10, 12, 217), "path_casing");
    assert_eq!(p.path_draft_core, rgb(0xE3C07F), "path_draft_core");
    assert_eq!(p.path_draft_tip, rgb(0xE3C07F), "path_draft_tip");
    assert_eq!(p.label_bg, rgba(18, 19, 22, 240), "label_bg");
    assert_eq!(p.label_border, rgba(255, 255, 255, 31), "label_border");
    assert_eq!(
        p.label_border_selected,
        rgb(0xC9A15A),
        "label_border_selected"
    );
    assert_eq!(p.label_text, rgb(0xECEEF1), "label_text");
    assert_eq!(p.label_placeholder, rgb(0x7A808A), "label_placeholder");

    // Inspector helper surfaces.
    assert_eq!(p.segmented_bg, rgb(0x101113), "segmented_bg");
    assert_eq!(p.segmented_active, rgb(0x202226), "segmented_active");
    assert_eq!(
        p.segmented_active_text,
        rgb(0xC9A15A),
        "segmented_active_text"
    );
    assert_eq!(p.segmented_text, rgb(0xB3B7BE), "segmented_text");
    assert_eq!(p.field_label, rgb(0x858A93), "field_label");
    assert_eq!(p.section_label, rgb(0x858A93), "section_label");
    assert_eq!(p.ledger_label, rgb(0x858A93), "ledger_label");
    assert_eq!(p.ledger_divider, rgba(255, 255, 255, 20), "ledger_divider");
    for (index, number) in p.ledger_numbers.iter().enumerate() {
        assert_eq!(*number, rgb(0xECEEF1), "ledger_numbers[{index}]");
    }
}

#[test]
fn dark_visuals_and_apply_use_the_atlas_palette() {
    let visuals = dark_visuals();
    let p = &ATLAS_MASTER;
    assert!(visuals.dark_mode);
    assert_eq!(visuals.panel_fill, p.bg);
    assert_eq!(visuals.window_fill, p.panel_2);
    assert_eq!(visuals.window_stroke.width, 1.0);
    assert_eq!(visuals.window_stroke.color, p.line);
    assert_eq!(visuals.window_corner_radius, egui::CornerRadius::same(8));
    assert_eq!(visuals.window_shadow.offset, [0, 6]);
    assert_eq!(visuals.window_shadow.blur, 16);
    assert_eq!(visuals.window_shadow.spread, 0);
    assert_eq!(visuals.window_shadow.color, p.floating_shadow);
    assert!(!visuals.window_highlight_topmost);
    assert_eq!(visuals.menu_corner_radius, egui::CornerRadius::same(6));
    assert_eq!(visuals.popup_shadow.offset, visuals.window_shadow.offset);
    assert_eq!(visuals.popup_shadow.blur, visuals.window_shadow.blur);
    assert_eq!(visuals.popup_shadow.color, p.floating_shadow);
    assert_eq!(visuals.extreme_bg_color, p.input_bg);
    assert_eq!(visuals.text_edit_bg_color, Some(p.input_bg));
    assert_eq!(visuals.faint_bg_color, p.panel_2);
    assert_eq!(visuals.override_text_color, Some(p.text));
    assert_eq!(visuals.hyperlink_color, p.accent);
    assert_eq!(visuals.warn_fg_color, p.accent_bright);
    assert_eq!(visuals.error_fg_color, p.danger);
    assert_eq!(visuals.selection.bg_fill, p.accent_soft);
    assert_eq!(visuals.selection.stroke.width, 1.0);
    assert_eq!(visuals.selection.stroke.color, p.text_selection);

    let control = egui::CornerRadius::same(4);
    let noninteractive = &visuals.widgets.noninteractive;
    assert_eq!(noninteractive.bg_fill, p.panel);
    assert_eq!(noninteractive.weak_bg_fill, p.panel);
    assert_eq!(noninteractive.bg_stroke.width, 1.0);
    assert_eq!(noninteractive.bg_stroke.color, p.line);
    assert_eq!(noninteractive.fg_stroke.color, p.text_2);
    assert_eq!(noninteractive.corner_radius, control);
    assert_eq!(noninteractive.expansion, 0.0);

    let inactive = &visuals.widgets.inactive;
    assert_eq!(inactive.bg_fill, p.panel_2);
    assert_eq!(inactive.weak_bg_fill, p.panel_2);
    assert_eq!(inactive.bg_stroke.color, p.line);
    assert_eq!(inactive.fg_stroke.color, p.text);
    assert_eq!(inactive.corner_radius, control);
    assert_eq!(inactive.expansion, 0.0);

    let hovered = &visuals.widgets.hovered;
    assert_eq!(hovered.bg_fill, p.panel_3);
    assert_eq!(hovered.weak_bg_fill, p.panel_3);
    assert_eq!(hovered.bg_stroke.width, 1.0);
    assert_eq!(hovered.bg_stroke.color, p.line_strong);
    assert_eq!(hovered.fg_stroke.color, p.text);
    assert_eq!(hovered.corner_radius, control);
    assert_eq!(hovered.expansion, 0.0);

    let active = &visuals.widgets.active;
    assert_eq!(active.bg_fill, p.accent);
    assert_eq!(active.weak_bg_fill, p.accent);
    assert_eq!(active.bg_stroke.width, 2.0);
    assert_eq!(active.bg_stroke.color, p.focus_ring);
    assert_eq!(active.fg_stroke.color, p.accent_ink);
    assert_eq!(active.corner_radius, control);
    assert_eq!(active.expansion, 0.0);

    let open = &visuals.widgets.open;
    assert_eq!(open.bg_fill, p.panel_3);
    assert_eq!(open.bg_stroke.color, p.line_strong);
    assert_eq!(open.fg_stroke.color, p.text);
    assert_eq!(open.corner_radius, control);
    assert_eq!(open.expansion, 0.0);

    let ctx = Context::default();
    apply(&ctx);
    let mut panel_fill = None;
    let mut text_color = None;
    run_ui_cleared(&ctx, screen_input(), |ui| {
        panel_fill = Some(ui.visuals().panel_fill);
        text_color = ui.visuals().override_text_color;
    });
    assert_eq!(panel_fill, Some(p.bg));
    assert_eq!(text_color, Some(p.text));
}

#[test]
fn text_contrast_meets_wcag_aa_on_adjacent_surfaces() {
    let p = &ATLAS_MASTER;
    let label_bg = composite(p.label_bg, p.viewport);
    let pairs = [
        ("text / panel", p.text, p.panel, 4.5),
        ("text / panel_2", p.text, p.panel_2, 4.5),
        ("text_2 / panel", p.text_2, p.panel, 4.5),
        ("muted / panel", p.muted, p.panel, 4.5),
        ("muted / panel_2", p.muted, p.panel_2, 4.5),
        ("muted / input_bg", p.muted, p.input_bg, 4.5),
        (
            "text_placeholder / input_bg",
            p.text_placeholder,
            p.input_bg,
            4.5,
        ),
        ("plaque_title / plaque_bg", p.plaque_title, p.plaque_bg, 4.5),
        ("plaque_desc / plaque_bg", p.plaque_desc, p.plaque_bg, 4.5),
        ("label_text / label_bg", p.label_text, label_bg, 4.5),
        (
            "label_placeholder / label_bg",
            p.label_placeholder,
            label_bg,
            4.5,
        ),
        ("saved_text / panel", p.saved_text, p.panel, 4.5),
        (
            "saved_text / saved_bg",
            p.saved_text,
            composite(p.saved_bg, p.panel),
            4.5,
        ),
        ("dirty_text / panel", p.dirty_text, p.panel, 4.5),
        (
            "dirty_text / dirty_bg",
            p.dirty_text,
            composite(p.dirty_bg, p.panel),
            4.5,
        ),
        ("danger_text / panel", p.danger_text, p.panel, 4.5),
        (
            "danger_text / danger_soft",
            p.danger_text,
            composite(p.danger_soft, p.panel),
            4.5,
        ),
        ("accent_ink / accent", p.accent_ink, p.accent, 4.5),
        (
            "segmented_active_text / segmented_active",
            p.segmented_active_text,
            p.segmented_active,
            4.5,
        ),
        (
            "segmented_text / segmented_bg",
            p.segmented_text,
            p.segmented_bg,
            4.5,
        ),
        ("field_label / panel", p.field_label, p.panel, 4.5),
        ("section_label / panel", p.section_label, p.panel, 4.5),
        ("ledger_label / panel", p.ledger_label, p.panel, 4.5),
        (
            "badge_text / badge_bg",
            p.badge_text,
            composite(p.badge_bg, p.panel),
            4.5,
        ),
        ("window_close_hover text", p.text, p.window_close_hover, 4.5),
        (
            "note ink / note bg",
            p.note_parchment.ink,
            p.note_parchment.bg,
            4.5,
        ),
        (
            "note muted / note bg",
            p.note_parchment.muted,
            p.note_parchment.bg,
            4.5,
        ),
        (
            "accent / accent_soft",
            p.accent,
            composite(p.accent_soft, p.panel),
            4.5,
        ),
        ("text_2 / panel_3", p.text_2, p.panel_3, 4.5),
    ];
    for (label, fg, bg, minimum) in pairs {
        assert_contrast(fg, bg, minimum, label);
    }
}

#[test]
fn focus_and_active_boundaries_meet_wcag_non_text_contrast() {
    let p = &ATLAS_MASTER;
    let pairs = [
        ("focus_ring / panel", p.focus_ring, p.panel, 3.0),
        ("focus_ring / panel_2", p.focus_ring, p.panel_2, 3.0),
        ("focus_ring / panel_3", p.focus_ring, p.panel_3, 3.0),
        ("focus_ring / chrome", p.focus_ring, p.chrome, 3.0),
        ("accent / panel", p.accent, p.panel, 3.0),
        ("accent / panel_2", p.accent, p.panel_2, 3.0),
        ("accent / input_bg", p.accent, p.input_bg, 3.0),
        ("accent_bright / panel", p.accent_bright, p.panel, 3.0),
        (
            "accent_border_strong / panel",
            p.accent_border_strong,
            p.panel,
            3.0,
        ),
        (
            "accent_border_strong / panel_2",
            p.accent_border_strong,
            p.panel_2,
            3.0,
        ),
        ("danger / panel", p.danger, p.panel, 3.0),
        (
            "focused input border accent / input_bg_focus",
            p.accent,
            p.input_bg_focus,
            3.0,
        ),
        (
            "note border_focus / note bg",
            p.note_parchment.border_focus,
            p.note_parchment.bg,
            3.0,
        ),
        (
            "frame_border_selected / frame_bg",
            p.frame_border_selected,
            p.frame_bg,
            3.0,
        ),
        (
            "selection_border / viewport",
            p.selection_border,
            p.viewport,
            3.0,
        ),
        (
            "label_border_selected / label_bg",
            p.label_border_selected,
            composite(p.label_bg, p.viewport),
            3.0,
        ),
    ];
    for (label, fg, bg, minimum) in pairs {
        assert_contrast(fg, bg, minimum, label);
    }

    // Hairline separators (line / line_soft / line_strong) and soft tints
    // (accent_border at 36%, danger_border at 35%) are decorative or
    // complementary indicators, never the sole control indicator; they are not
    // held to the 3:1 non-text threshold here.
    let soft_accent_border = contrast_ratio(p.accent_border, p.panel);
    assert!(
        soft_accent_border > 1.5,
        "soft accent border should stay visible: {soft_accent_border:.2}"
    );
}

#[test]
fn group_colors_cover_all_six_variants_without_duplicates() {
    assert_eq!(GROUP_COLORS.len(), 6);
    let listed: HashSet<GroupColor> = GROUP_COLORS.into_iter().collect();
    assert_eq!(listed.len(), 6, "GROUP_COLORS must not contain duplicates");
    let expected: HashSet<GroupColor> = ALL_GROUP_COLORS.into_iter().collect();
    assert_eq!(listed, expected);
    for color in ALL_GROUP_COLORS {
        assert!(GROUP_COLORS.contains(&color), "{color:?} must be listed");
    }
}

#[test]
fn group_color_helpers_are_consistent_and_distinct() {
    let expected_targets = [
        (GroupColor::Gold, 0xC9A15Au32),
        (GroupColor::Mint, 0x7FB3A6),
        (GroupColor::Rose, 0xC98A9A),
        (GroupColor::Sky, 0x7FA6C9),
        (GroupColor::Violet, 0xA594C9),
        (GroupColor::Slate, 0x8F99A3),
    ];
    let mut bases = HashSet::new();
    let mut brights = HashSet::new();
    for (color, target_hex) in expected_targets {
        let base = group_base(color);
        let bright = group_bright(color);
        let soft = group_soft(color);
        let border = group_border(color);
        let expected_base = match color {
            GroupColor::Gold => ATLAS_MASTER.group_gold,
            GroupColor::Mint => ATLAS_MASTER.group_mint,
            GroupColor::Rose => ATLAS_MASTER.group_rose,
            GroupColor::Sky => ATLAS_MASTER.group_sky,
            GroupColor::Violet => ATLAS_MASTER.group_violet,
            GroupColor::Slate => ATLAS_MASTER.group_slate,
        };
        let expected_bright = match color {
            GroupColor::Gold => ATLAS_MASTER.group_gold_bright,
            GroupColor::Mint => ATLAS_MASTER.group_mint_bright,
            GroupColor::Rose => ATLAS_MASTER.group_rose_bright,
            GroupColor::Sky => ATLAS_MASTER.group_sky_bright,
            GroupColor::Violet => ATLAS_MASTER.group_violet_bright,
            GroupColor::Slate => ATLAS_MASTER.group_slate_bright,
        };
        assert_eq!(base, expected_base, "{color:?} base color");
        assert_eq!(base, rgb(target_hex), "{color:?} target base hex");
        assert_eq!(bright, expected_bright, "{color:?} bright color");
        assert_eq!(base.a(), 255, "{color:?} base must be opaque");
        assert_eq!(bright.a(), 255, "{color:?} bright must be opaque");
        assert_ne!(base, Color32::TRANSPARENT);
        assert_ne!(bright, Color32::TRANSPARENT);
        assert_ne!(base, bright, "{color:?} base and bright must differ");
        assert_eq!(
            soft,
            rgba(base.r(), base.g(), base.b(), 26),
            "{color:?} soft = rgba(base, .10)"
        );
        assert_eq!(soft.a(), 26, "{color:?} soft alpha");
        assert_eq!(
            border,
            rgba(bright.r(), bright.g(), bright.b(), 191),
            "{color:?} border = rgba(bright, .75)"
        );
        assert_eq!(border.a(), 191, "{color:?} border alpha");
        assert!(bases.insert(base), "{color:?} base must be unique");
        assert!(brights.insert(bright), "{color:?} bright must be unique");
    }
}

#[test]
fn path_colors_match_kind_contract_and_are_distinct() {
    let expected = [
        (PathKind::Road, 0xC9A15Au32, 0xE3C07F),
        (PathKind::Trail, 0xC98A63, 0xE5B195),
        (PathKind::Secret, 0x7FB3A6, 0xB1D9CF),
    ];
    let mut bases = HashSet::new();
    let mut brights = HashSet::new();
    for (kind, base_hex, bright_hex) in expected {
        let colors = path_colors(kind);
        assert_eq!(colors.base, rgb(base_hex), "{kind:?} base");
        assert_eq!(colors.bright, rgb(bright_hex), "{kind:?} bright");
        assert_eq!(colors.base.a(), 255, "{kind:?} base must be opaque");
        assert_eq!(colors.bright.a(), 255, "{kind:?} bright must be opaque");
        assert_ne!(colors.base, colors.bright);
        assert!(bases.insert(colors.base), "{kind:?} base must be unique");
        assert!(
            brights.insert(colors.bright),
            "{kind:?} bright must be unique"
        );
    }
    assert_eq!(path_colors(PathKind::Road).base, ATLAS_MASTER.road);
    assert_eq!(path_colors(PathKind::Trail).base, ATLAS_MASTER.trail);
    assert_eq!(path_colors(PathKind::Secret).base, ATLAS_MASTER.secret);
    assert_eq!(path_colors(PathKind::Road).bright, ATLAS_MASTER.road_bright);
    assert_eq!(
        path_colors(PathKind::Trail).bright,
        ATLAS_MASTER.trail_bright
    );
    assert_eq!(
        path_colors(PathKind::Secret).bright,
        ATLAS_MASTER.secret_bright
    );
}

#[test]
fn note_tones_are_flat_cards_with_distinct_stripes_and_labels() {
    let expected_stripes = [
        (NoteTone::Parchment, 0xB9A273u32),
        (NoteTone::Ink, 0x7E8794),
        (NoteTone::Wine, 0xB07A82),
    ];
    let mut stripes = HashSet::new();
    for (tone, stripe_hex) in expected_stripes {
        let colors = note_colors(tone);
        assert_eq!(colors.bg, rgb(0x1A1B1E), "{tone:?} flat card background");
        assert_eq!(colors.bg.a(), 255, "{tone:?} background must be opaque");
        assert_eq!(colors.border, rgba(255, 255, 255, 20), "{tone:?} border");
        assert_eq!(colors.border_focus, rgb(0xC9A15A), "{tone:?} border_focus");
        assert_eq!(
            colors.border_focus, ATLAS_MASTER.accent,
            "{tone:?} focus accent"
        );
        assert_eq!(colors.ink, rgb(0xECEEF1), "{tone:?} ink");
        assert_eq!(colors.ink.a(), 255, "{tone:?} ink must be opaque");
        assert_eq!(colors.muted, rgb(0xA2A7AF), "{tone:?} muted");
        assert_eq!(
            colors.foot_line,
            rgba(255, 255, 255, 18),
            "{tone:?} foot_line"
        );
        assert_eq!(colors.stripe, rgb(stripe_hex), "{tone:?} stripe hex");
        assert_eq!(colors.stripe.a(), 255, "{tone:?} stripe must be opaque");
        assert!(
            stripes.insert(colors.stripe),
            "{tone:?} stripe must be unique"
        );
        let meta = note_meta(tone);
        assert!(!meta.label.is_empty(), "{tone:?} label must not be empty");
        assert!(!meta.kicker.is_empty(), "{tone:?} kicker must not be empty");
    }
    assert_eq!(stripes.len(), 3);
    assert_eq!(
        note_colors(NoteTone::Parchment),
        ATLAS_MASTER.note_parchment
    );
    assert_eq!(note_colors(NoteTone::Ink), ATLAS_MASTER.note_ink);
    assert_eq!(note_colors(NoteTone::Wine), ATLAS_MASTER.note_wine);
    assert_eq!(note_meta(NoteTone::Parchment).label, "Пергамент");
    assert_eq!(note_meta(NoteTone::Ink).label, "Ночная");
    assert_eq!(note_meta(NoteTone::Wine).label, "Печать");
    assert_eq!(note_meta(NoteTone::Parchment).kicker, "Заметка Мастера");
    assert_eq!(note_meta(NoteTone::Ink).kicker, "Для Мастера");
    assert_eq!(note_meta(NoteTone::Wine).kicker, "Тайна кампании");
}

#[test]
fn status_colors_follow_saved_dirty_and_neutral_contract() {
    let neutral = status_colors(StatusKind::Neutral);
    assert_eq!(neutral.text, ATLAS_MASTER.text_2);
    assert_eq!(neutral.background, ATLAS_MASTER.surface_hover);
    assert_eq!(neutral.border, Color32::TRANSPARENT);
    assert_eq!(neutral.dot, ATLAS_MASTER.muted);

    let saved = status_colors(StatusKind::Saved);
    assert_eq!(saved.text, ATLAS_MASTER.saved_text);
    assert_eq!(saved.dot, ATLAS_MASTER.saved_dot);
    assert_eq!(saved.background, ATLAS_MASTER.saved_bg);
    assert_eq!(saved.border, ATLAS_MASTER.saved_border);
    assert_eq!(saved.text, rgb(0xA9CDBF));
    assert_eq!(saved.dot, rgb(0x7FB3A6));

    let dirty = status_colors(StatusKind::Dirty);
    assert_eq!(dirty.text, ATLAS_MASTER.dirty_text);
    assert_eq!(dirty.dot, ATLAS_MASTER.dirty_dot);
    assert_eq!(dirty.background, ATLAS_MASTER.dirty_bg);
    assert_eq!(dirty.border, ATLAS_MASTER.dirty_border);
    assert_eq!(dirty.text, rgb(0xDCC08A));
    assert_eq!(dirty.dot, rgb(0xC9A15A));
}

#[test]
fn with_alpha_replaces_only_alpha() {
    let base = Color32::from_rgb(10, 20, 30);
    let faded = with_alpha(base, 128);
    assert_eq!(faded, Color32::from_rgba_unmultiplied(10, 20, 30, 128));
    assert_eq!(faded.a(), 128);
    assert_eq!(with_alpha(base, 255), base);
}

#[test]
fn embedded_font_bytes_are_non_empty_ttf_or_otf() {
    let fonts: [(&str, &[u8]); 7] = [
        ("Inter Regular", INTER_REGULAR),
        ("Inter Medium", INTER_MEDIUM),
        ("Inter SemiBold", INTER_SEMIBOLD),
        ("PT Serif Regular", PT_SERIF_REGULAR),
        ("PT Serif Bold", PT_SERIF_BOLD),
        ("JetBrains Mono Regular", JETBRAINS_MONO_REGULAR),
        ("JetBrains Mono Bold", JETBRAINS_MONO_BOLD),
    ];
    for (name, bytes) in fonts {
        assert!(bytes.len() > 10_000, "{name} bytes must be non-empty");
        let tag: [u8; 4] = bytes
            .get(..4)
            .and_then(|head| head.try_into().ok())
            .unwrap_or_else(|| panic!("{name} must have a 4-byte signature"));
        let valid = tag == [0x00, 0x01, 0x00, 0x00]
            || &tag == b"OTTO"
            || &tag == b"true"
            || &tag == b"ttcf";
        assert!(
            valid,
            "{name} must be a TTF/OTF font, got signature {tag:?}"
        );
    }
}

#[test]
fn font_assets_replace_pt_sans_with_inter_and_keep_ofl_licenses() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts");
    for present in [
        "Inter-Regular.ttf",
        "Inter-Medium.ttf",
        "Inter-SemiBold.ttf",
        "OFL-Inter.txt",
        "PT_Serif-Web-Regular.ttf",
        "PT_Serif-Web-Bold.ttf",
        "JetBrainsMono-Regular.ttf",
        "JetBrainsMono-Bold.ttf",
    ] {
        let path = dir.join(present);
        assert!(path.is_file(), "font asset must exist: {}", path.display());
        let meta = std::fs::metadata(&path).expect("font asset metadata");
        assert!(meta.len() > 100, "font asset must not be empty: {present}");
    }
    for removed in [
        "PT_Sans-Web-Regular.ttf",
        "PT_Sans-Web-Bold.ttf",
        "OFL-PT-Sans.txt",
    ] {
        let path = dir.join(removed);
        assert!(
            !path.exists(),
            "PT Sans asset must be removed: {}",
            path.display()
        );
    }
    let license = std::fs::read_to_string(dir.join("OFL-Inter.txt")).expect("OFL-Inter.txt");
    assert!(
        license.contains("SIL Open Font License"),
        "Inter license must be the SIL OFL"
    );
    // Keys and family names must no longer mention PT Sans.
    assert_eq!(KEY_SANS, "inter-regular");
    assert_eq!(KEY_SANS_MEDIUM, "inter-medium");
    assert_eq!(KEY_SANS_BOLD, "inter-semibold");
    assert_eq!(FAMILY_SANS, "Inter");
    assert_eq!(FAMILY_SANS_MEDIUM, "Inter Medium");
    assert_eq!(FAMILY_SANS_BOLD, "Inter SemiBold");
    for key in [KEY_SANS, KEY_SANS_MEDIUM, KEY_SANS_BOLD] {
        assert!(!key.contains("pt-sans") && !key.contains("pt_sans"));
    }
    for family in [FAMILY_SANS, FAMILY_SANS_MEDIUM, FAMILY_SANS_BOLD] {
        assert!(family.contains("Inter"));
        assert!(!family.contains("PT Sans"));
    }
}

#[test]
fn build_font_definitions_registers_all_families() {
    let definitions = build_font_definitions();
    let keys = [
        KEY_SANS,
        KEY_SANS_MEDIUM,
        KEY_SANS_BOLD,
        KEY_SERIF,
        KEY_SERIF_BOLD,
        KEY_MONO,
        KEY_MONO_BOLD,
    ];
    for key in keys {
        assert!(
            definitions.font_data.contains_key(key),
            "font_data must contain key {key}"
        );
    }
    assert!(definitions.font_data.len() >= keys.len());
    // All three Inter weights are registered as separate keys/faces.
    assert!(definitions.font_data.contains_key(KEY_SANS));
    assert!(definitions.font_data.contains_key(KEY_SANS_MEDIUM));
    assert!(definitions.font_data.contains_key(KEY_SANS_BOLD));
    assert_ne!(KEY_SANS, KEY_SANS_MEDIUM);
    assert_ne!(KEY_SANS_MEDIUM, KEY_SANS_BOLD);

    let proportional = definitions
        .families
        .get(&FontFamily::Proportional)
        .expect("Proportional family must exist");
    assert_eq!(proportional.first().map(String::as_str), Some(KEY_SANS));
    assert!(proportional.contains(&KEY_SANS.to_owned()));
    assert!(proportional.contains(&KEY_SANS_MEDIUM.to_owned()));
    assert!(proportional.contains(&KEY_SANS_BOLD.to_owned()));
    let monospace = definitions
        .families
        .get(&FontFamily::Monospace)
        .expect("Monospace family must exist");
    assert_eq!(monospace.first().map(String::as_str), Some(KEY_MONO));

    let expected_first = [
        (FAMILY_SANS, KEY_SANS),
        (FAMILY_SANS_MEDIUM, KEY_SANS_MEDIUM),
        (FAMILY_SANS_BOLD, KEY_SANS_BOLD),
        (FAMILY_SERIF, KEY_SERIF),
        (FAMILY_SERIF_BOLD, KEY_SERIF_BOLD),
        (FAMILY_MONO, KEY_MONO),
        (FAMILY_MONO_BOLD, KEY_MONO_BOLD),
    ];
    for (name, first_key) in expected_first {
        let chain = definitions
            .families
            .get(&FontFamily::Name(name.into()))
            .unwrap_or_else(|| panic!("family {name} must be registered"));
        assert_eq!(chain.first().map(String::as_str), Some(first_key));
        assert!(chain.contains(&first_key.to_owned()));
    }
    assert_eq!(FAMILIES.len(), 7);
    for name in FAMILIES {
        assert!(
            definitions
                .families
                .contains_key(&FontFamily::Name(name.into())),
            "FAMILIES entry {name} must be registered"
        );
    }
}

#[test]
fn font_roles_map_to_named_families_and_font_ids() {
    let roles = [
        (FontRole::Sans, FAMILY_SANS),
        (FontRole::SansMedium, FAMILY_SANS_MEDIUM),
        (FontRole::SansBold, FAMILY_SANS_BOLD),
        (FontRole::Serif, FAMILY_SERIF),
        (FontRole::SerifBold, FAMILY_SERIF_BOLD),
        (FontRole::Mono, FAMILY_MONO),
        (FontRole::MonoBold, FAMILY_MONO_BOLD),
    ];
    let mut families = HashSet::new();
    for (role, family_name) in roles {
        assert_eq!(role.family_name(), family_name);
        assert_eq!(role.family(), FontFamily::Name(family_name.into()));
        let font_id = role.font_id(16.0);
        assert_eq!(font_id.size, 16.0);
        assert_eq!(font_id.family, role.family());
        assert!(
            families.insert(role.family_name()),
            "{role:?} family unique"
        );
    }
    assert_eq!(families.len(), 7);
}

#[test]
fn installed_fonts_layout_cyrillic_in_every_embedded_face() {
    let ctx = Context::default();
    install_fonts(&ctx);
    install_fonts(&ctx);

    let mut measured = Vec::new();
    run_ui_cleared(&ctx, screen_input(), |ui| {
        for role in [
            FontRole::Sans,
            FontRole::SansMedium,
            FontRole::SansBold,
            FontRole::Serif,
            FontRole::SerifBold,
            FontRole::Mono,
            FontRole::MonoBold,
        ] {
            for sample in [
                "Атлас Мастера 123",
                "Ёжик, съешь ещё щуку — «Атлас»… × ± №",
                "Inter PT Serif JetBrains Mono",
            ] {
                let galley = ui.painter().layout_no_wrap(
                    sample.to_owned(),
                    role.font_id(16.0),
                    Color32::WHITE,
                );
                assert!(
                    galley.size().x > 0.0 && galley.size().y > 0.0,
                    "{role:?} must layout non-empty text for {sample:?}"
                );
            }
            let galley = ui.painter().layout_no_wrap(
                "Атлас Мастера 123".to_owned(),
                role.font_id(16.0),
                Color32::WHITE,
            );
            measured.push((role, galley.size().x));
        }
    });
    assert_eq!(measured.len(), 7);
    for (role, width) in &measured {
        assert!(width.is_finite() && *width > 0.0, "{role:?} width {width}");
    }
    let width_of = |role: FontRole| {
        measured
            .iter()
            .find(|(candidate, _)| *candidate == role)
            .map(|(_, width)| *width)
            .expect("role measured")
    };
    // Distinct faces must actually have been installed: monospace and serif
    // cannot collapse onto the Inter metrics.
    assert_ne!(
        width_of(FontRole::Mono),
        width_of(FontRole::Sans),
        "JetBrains Mono must not use Inter metrics"
    );
    assert_ne!(
        width_of(FontRole::SerifBold),
        width_of(FontRole::SansBold),
        "PT Serif Bold must not use Inter SemiBold metrics"
    );
}
