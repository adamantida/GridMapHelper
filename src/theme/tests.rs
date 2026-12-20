//! Модульные тесты Task 9 для темы: токены плотности, палитра, группы, тона и шрифты.

use std::collections::HashSet;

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

const ALL_NOTE_TONES: [NoteTone; 3] = [NoteTone::Parchment, NoteTone::Ink, NoteTone::Wine];

const ALL_PATH_KINDS: [PathKind; 3] = [PathKind::Road, PathKind::Trail, PathKind::Secret];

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

#[test]
fn inspector_density_tokens_match_the_contract() {
    assert_eq!(INSPECTOR_WIDTH, 400.0);
    assert_eq!(INSPECTOR_WIDTH_NARROW, 360.0);
    assert_eq!(INSPECTOR_NARROW_BREAKPOINT, 1320.0);
    assert_eq!(INSPECTOR_SIDE_PADDING, 18.0);
    assert_eq!(INSPECTOR_SIDE_PADDING_NARROW, 16.0);
    assert_eq!(INSPECTOR_TOP_PADDING, 18.0);
    assert_eq!(INSPECTOR_BOTTOM_PADDING, 24.0);
    assert_eq!(SECTION_GAP, 14.0);
    assert_eq!(SECTION_HEAD_GAP, 9.0);
    assert_eq!(FIELD_HEIGHT, 34.0);
    assert_eq!(BUTTON_HEIGHT, 34.0);
    assert_eq!(DENSE_ROW_HEIGHT, 34.0);
    assert_eq!(LEDGER_HEIGHT, 34.0);
    assert_eq!(HEADING_SIZE, 22.0);
    assert_eq!(BODY_SIZE_MIN, 11.5);
    assert_eq!(BODY_SIZE_MAX, 12.5);
    let (body_min, body_max) = (BODY_SIZE_MIN, BODY_SIZE_MAX);
    assert!(body_min >= 11.5 && body_max <= 12.5);

    let wide = InspectorDensity::WIDE;
    assert_eq!(wide.width, 400.0);
    assert_eq!(wide.side_padding, 18.0);
    assert_eq!(wide.section_gap, 14.0);
    assert_eq!(wide.field_height, 34.0);
    assert_eq!(wide.button_height, 34.0);
    assert_eq!(wide.dense_row_height, 34.0);
    assert_eq!(wide.ledger_height, 34.0);
    assert_eq!(wide.heading_size, 22.0);
    assert_eq!(wide.body_size, 12.5);
    assert_eq!(wide.small_size, 11.5);

    let narrow = InspectorDensity::NARROW;
    assert_eq!(narrow.width, 360.0);
    assert_eq!(narrow.side_padding, 16.0);
    assert_eq!(narrow.field_height, FIELD_HEIGHT);
    assert_eq!(narrow.ledger_height, LEDGER_HEIGHT);

    assert_eq!(InspectorDensity::default(), InspectorDensity::WIDE);
    assert_eq!(
        InspectorDensity::for_window_width(1320.0),
        InspectorDensity::NARROW
    );
    assert_eq!(
        InspectorDensity::for_window_width(1320.1),
        InspectorDensity::WIDE
    );
    assert_eq!(
        InspectorDensity::for_window_width(1600.0),
        InspectorDensity::WIDE
    );
    assert_eq!(
        InspectorDensity::for_window_width(900.0),
        InspectorDensity::NARROW
    );
}

#[test]
fn palette_is_dark_and_exposes_canvas_metrics() {
    assert_eq!(palette(), &ATLAS_MASTER);
    assert_eq!(Palette::default(), ATLAS_MASTER);
    assert_eq!(ATLAS_MASTER.bg, Color32::from_rgb(0x0d, 0x11, 0x0e));
    assert_eq!(ATLAS_MASTER.panel, Color32::from_rgb(0x14, 0x19, 0x14));
    assert_eq!(ATLAS_MASTER.accent, Color32::from_rgb(0xea, 0xb2, 0x5c));
    assert_eq!(ATLAS_MASTER.text, Color32::from_rgb(0xf2, 0xea, 0xd9));
    assert_eq!(ATLAS_MASTER.bg.a(), 255);
    assert!(ATLAS_MASTER.bg.r() < 64 && ATLAS_MASTER.bg.g() < 64 && ATLAS_MASTER.bg.b() < 64);
    assert_eq!(
        ATLAS_MASTER.compass_watermark,
        Color32::from_rgba_unmultiplied(240, 216, 168, 14)
    );
    assert_eq!(ATLAS_MASTER.compass_watermark.a(), 14);

    assert_eq!(FRAME_RADIUS, 15.0);
    assert_eq!(FRAME_MEDIA_RADIUS, 8.0);
    assert_eq!(FRAME_INNER_RADIUS, 12.0);
    assert_eq!(PLAQUE_RADIUS, 10.0);
    assert_eq!(NOTE_RADIUS, 12.0);
    assert_eq!(ANCHOR_RADIUS, 14.0);
    assert_eq!(ANCHOR_DOT_RADIUS, 4.5);
    assert_eq!(RESIZE_HANDLE_RADIUS, 12.0);
    assert_eq!(WAYPOINT_RADIUS, 6.5);
    assert_eq!(GROUP_FRAME_PAD, 10.0);
    assert_eq!(GROUP_FRAME_RADIUS, 18.0);
    assert_eq!(DOT_GRID_SPACING, 28.0);
}

#[test]
fn dark_visuals_and_apply_use_the_atlas_palette() {
    let visuals = dark_visuals();
    let p = &ATLAS_MASTER;
    assert_eq!(visuals.panel_fill, p.bg);
    assert_eq!(visuals.window_fill, p.panel);
    assert_eq!(visuals.extreme_bg_color, p.input_bg);
    assert_eq!(visuals.faint_bg_color, p.panel_2);
    assert_eq!(visuals.override_text_color, Some(p.text));
    assert_eq!(visuals.hyperlink_color, p.accent);
    assert_eq!(visuals.error_fg_color, p.danger);
    assert_eq!(visuals.selection.bg_fill, p.accent_soft);
    assert_eq!(visuals.widgets.noninteractive.bg_fill, p.panel);
    assert_eq!(visuals.widgets.inactive.bg_fill, p.panel_2);
    assert_eq!(visuals.widgets.hovered.bg_fill, p.panel_3);
    assert_eq!(visuals.widgets.active.bg_fill, p.accent);
    assert_eq!(visuals.widgets.active.fg_stroke.color, p.accent_ink);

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
    let mut bases = HashSet::new();
    let mut brights = HashSet::new();
    for color in ALL_GROUP_COLORS {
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
        assert_eq!(bright, expected_bright, "{color:?} bright color");
        assert_eq!(base.a(), 255, "{color:?} base must be opaque");
        assert_eq!(bright.a(), 255, "{color:?} bright must be opaque");
        assert_ne!(base, Color32::TRANSPARENT);
        assert_ne!(bright, Color32::TRANSPARENT);
        assert_ne!(base, bright, "{color:?} base and bright must differ");
        assert_eq!(soft.a(), 28, "{color:?} soft alpha");
        assert_eq!(border.a(), 184, "{color:?} border alpha");
        assert!(bases.insert(base), "{color:?} base must be unique");
        assert!(brights.insert(bright), "{color:?} bright must be unique");
    }
}

#[test]
fn path_colors_differ_for_each_path_kind() {
    let mut bases = HashSet::new();
    let mut brights = HashSet::new();
    for kind in ALL_PATH_KINDS {
        let colors = path_colors(kind);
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
        path_colors(PathKind::Secret).bright,
        ATLAS_MASTER.secret_bright
    );
}

#[test]
fn note_tones_have_distinct_colors_and_labels() {
    let mut inks = HashSet::new();
    let mut backgrounds = HashSet::new();
    for tone in ALL_NOTE_TONES {
        let colors = note_colors(tone);
        assert_eq!(colors.ink.a(), 255, "{tone:?} ink must be opaque");
        assert_eq!(colors.bg_top.a(), 255, "{tone:?} background must be opaque");
        assert_ne!(colors.bg_top, colors.bg_bottom, "{tone:?} gradient");
        assert!(inks.insert(colors.ink), "{tone:?} ink must be unique");
        assert!(
            backgrounds.insert(colors.bg_top),
            "{tone:?} background must be unique"
        );
        let meta = note_meta(tone);
        assert!(!meta.label.is_empty(), "{tone:?} label must not be empty");
        assert!(!meta.kicker.is_empty(), "{tone:?} kicker must not be empty");
    }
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
fn with_alpha_replaces_only_alpha() {
    let base = Color32::from_rgb(10, 20, 30);
    let faded = with_alpha(base, 128);
    assert_eq!(faded, Color32::from_rgba_unmultiplied(10, 20, 30, 128));
    assert_eq!(faded.a(), 128);
    assert_eq!(with_alpha(base, 255), base);
}

#[test]
fn embedded_font_bytes_are_non_empty_ttf_or_otf() {
    let fonts: [(&str, &[u8]); 6] = [
        ("PT Serif Regular", PT_SERIF_REGULAR),
        ("PT Serif Bold", PT_SERIF_BOLD),
        ("PT Sans Regular", PT_SANS_REGULAR),
        ("PT Sans Bold", PT_SANS_BOLD),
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
fn build_font_definitions_registers_all_families() {
    let definitions = build_font_definitions();
    let keys = [
        KEY_SANS,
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

    let proportional = definitions
        .families
        .get(&FontFamily::Proportional)
        .expect("Proportional family must exist");
    assert_eq!(proportional.first().map(String::as_str), Some(KEY_SANS));
    let monospace = definitions
        .families
        .get(&FontFamily::Monospace)
        .expect("Monospace family must exist");
    assert_eq!(monospace.first().map(String::as_str), Some(KEY_MONO));

    let expected_first = [
        (FAMILY_SANS, KEY_SANS),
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
        (FontRole::SansBold, FAMILY_SANS_BOLD),
        (FontRole::Serif, FAMILY_SERIF),
        (FontRole::SerifBold, FAMILY_SERIF_BOLD),
        (FontRole::Mono, FAMILY_MONO),
        (FontRole::MonoBold, FAMILY_MONO_BOLD),
    ];
    for (role, family_name) in roles {
        assert_eq!(role.family_name(), family_name);
        assert_eq!(role.family(), FontFamily::Name(family_name.into()));
        let font_id = role.font_id(16.0);
        assert_eq!(font_id.size, 16.0);
        assert_eq!(font_id.family, role.family());
    }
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
            FontRole::SansBold,
            FontRole::Serif,
            FontRole::SerifBold,
            FontRole::Mono,
            FontRole::MonoBold,
        ] {
            let galley = ui.painter().layout_no_wrap(
                "Атлас Мастера 123".to_owned(),
                role.font_id(16.0),
                Color32::WHITE,
            );
            assert!(
                galley.size().x > 0.0 && galley.size().y > 0.0,
                "{role:?} must layout non-empty text"
            );
            measured.push((role, galley.size().x));
        }
    });
    assert_eq!(measured.len(), 6);
    for (role, width) in measured {
        assert!(width.is_finite() && width > 0.0, "{role:?} width {width}");
    }
}
