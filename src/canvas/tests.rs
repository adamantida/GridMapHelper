//! Модульные тесты Task 9 для полотна: текст, LRU-кэш текстур, z-order, overlay и headless-рендер.

use std::collections::HashSet;
use std::io::Cursor;
use std::time::{Duration, Instant};

use egui::{Color32, ColorImage, Context, Pos2, RawInput, Rect, vec2};

use crate::app::state::{BlockRef, Selection, TabId};
use crate::assets::{AssetStatus, AssetStore, DecodedImage, ImageAsset, encode_data_url};
use crate::canvas::*;
use crate::geometry::{Camera, Rect as WorldRect, anchor_world_pos_by_id, label_obstacles};
use crate::model::*;
use crate::theme::fonts::FontRole;

fn input() -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0))),
        ..Default::default()
    }
}

/// Runs one headless pass and clears its texture delta before `FullOutput` is
/// dropped: egui 0.38 panics in `TexturesDelta::drop` on unapplied deltas.
fn run_ui_cleared<R>(ctx: &Context, input: RawInput, mut run: impl FnMut(&mut egui::Ui) -> R) -> R {
    let mut result = None;
    let mut output = ctx.run_ui(input, |ui| {
        result = Some(run(ui));
    });
    output.textures_delta.clear();
    result.expect("run_ui must invoke the closure exactly once")
}

/// Runs one headless pass and returns the repaint delay requested for the root viewport.
fn run_ui_with_repaint<R>(
    ctx: &Context,
    input: RawInput,
    mut run: impl FnMut(&mut egui::Ui) -> R,
) -> (R, Duration) {
    let mut result = None;
    let mut output = ctx.run_ui(input, |ui| {
        result = Some(run(ui));
    });
    output.textures_delta.clear();
    let repaint_delay = output
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .map_or(Duration::MAX, |viewport| viewport.repaint_delay);
    let value = result.expect("run_ui must invoke the closure exactly once");
    (value, repaint_delay)
}

fn warmed_ctx() -> Context {
    let ctx = Context::default();
    run_ui_cleared(&ctx, input(), |_ui| {});
    ctx
}

fn headless_ctx() -> Context {
    let ctx = Context::default();
    crate::theme::install_fonts(&ctx);
    run_ui_cleared(&ctx, input(), |_ui| {});
    ctx
}

/// Context warmed by two passes so egui's startup repaint is fully consumed.
fn quiescent_ctx() -> Context {
    let ctx = Context::default();
    run_ui_cleared(&ctx, input(), |_ui| {});
    run_ui_cleared(&ctx, input(), |_ui| {});
    ctx
}

fn run_frame(
    ctx: &Context,
    viewport: Rect,
    state: &CanvasRenderState<'_>,
    textures: &mut TextureCache,
) -> CanvasFrameInfo {
    run_ui_cleared(ctx, input(), |ui| {
        render_canvas(ui.painter(), viewport, state, textures)
    })
}

fn assert_close(actual: f32, expected: f32, eps: f32) {
    assert!(
        (actual - expected).abs() <= eps,
        "expected {expected} ± {eps}, got {actual}"
    );
}

fn png_data_url_with_size(width: u32, height: u32) -> String {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 40, 40, 255]));
    let mut cursor = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut cursor, image::ImageFormat::Png)
        .expect("test PNG must encode");
    encode_data_url("image/png", cursor.get_ref())
}

fn png_data_url() -> String {
    png_data_url_with_size(3, 2)
}

fn demo_project() -> Project {
    let group_id = GroupId::from("grp-1");
    let anchor = |id: &str, name: &str, u: f32, v: f32| Anchor {
        id: AnchorId::from(id),
        name: name.to_owned(),
        u,
        v,
        size: None,
    };
    let path = |id: &str,
                from: &str,
                to: &str,
                name: &str,
                kind: PathKind,
                shape: PathShape,
                routing: PathRouting,
                bend: f32,
                z_index: i32| Path {
        id: PathId::from(id),
        from: AnchorId::from(from),
        to: AnchorId::from(to),
        name: name.to_owned(),
        duration: "2 дня".to_owned(),
        travel_hours: 48.0,
        kind,
        shape,
        routing,
        bidirectional: false,
        bend,
        waypoints: Vec::new(),
        description: String::new(),
        z_index,
        hidden: false,
        locked: false,
    };
    Project {
        title: "Земли Семи Ветров".to_owned(),
        locations: vec![
            Location {
                id: LocationId::from("loc-a"),
                title: "Старый перевал".to_owned(),
                description: "Горный тракт и застава.".to_owned(),
                image: AssetId::from("asset-a"),
                x: 0.0,
                y: 0.0,
                width: 300.0,
                aspect: 1.5,
                anchors: vec![
                    anchor("pin-a", "Северные ворота", 0.2, 0.2),
                    anchor("pin-b", "Смотровая площадка", 0.9, 0.5),
                ],
                z_index: 0,
                group_id: Some(group_id.clone()),
                hidden: false,
                locked: false,
            },
            Location {
                id: LocationId::from("loc-b"),
                title: "Северная гавань".to_owned(),
                description: "Вольный порт, где начинаются слухи.".to_owned(),
                image: AssetId::from("asset-b"),
                x: 700.0,
                y: 40.0,
                width: 300.0,
                aspect: 1.5,
                anchors: vec![
                    anchor("pin-c", "Рыночная площадь", 0.5, 0.5),
                    anchor("pin-d", "Южные ворота", 0.2, 0.7),
                ],
                z_index: 0,
                group_id: None,
                hidden: false,
                locked: false,
            },
        ],
        paths: vec![
            path(
                "way-curved",
                "pin-a",
                "pin-c",
                "Соляной тракт",
                PathKind::Road,
                PathShape::Curved,
                PathRouting::Over,
                0.16,
                5,
            ),
            path(
                "way-flex",
                "pin-b",
                "pin-d",
                "Гибкая тропа",
                PathKind::Trail,
                PathShape::Flex,
                PathRouting::Over,
                0.0,
                6,
            ),
            path(
                "way-angular",
                "pin-a",
                "pin-d",
                "Угольный спуск",
                PathKind::Secret,
                PathShape::Angular,
                PathRouting::Over,
                0.0,
                7,
            ),
            path(
                "way-around",
                "pin-b",
                "pin-c",
                "Обходной путь",
                PathKind::Road,
                PathShape::Curved,
                PathRouting::Around,
                0.1,
                8,
            ),
        ],
        notes: vec![
            Note {
                id: NoteId::from("note-1"),
                x: 30.0,
                y: 20.0,
                width: NOTE_DEFAULT_WIDTH,
                height: None,
                tone: NoteTone::Parchment,
                title: "Слух из таверны".to_owned(),
                text: "На перевале снова видели огни.".to_owned(),
                z_index: 0,
                group_id: Some(group_id.clone()),
                attachment: Some(NoteAttachment::Location {
                    location_id: LocationId::from("loc-a"),
                    u: 0.1,
                    v: 0.1,
                }),
                hidden: false,
                locked: false,
            },
            Note {
                id: NoteId::from("note-2"),
                x: 420.0,
                y: 330.0,
                width: NOTE_DEFAULT_WIDTH,
                height: None,
                tone: NoteTone::Ink,
                title: "Тайна обсерватории".to_owned(),
                text: "Астроном не отвечает на письма.".to_owned(),
                z_index: 0,
                group_id: None,
                attachment: None,
                hidden: false,
                locked: false,
            },
        ],
        groups: vec![Group {
            id: group_id,
            name: "Северный путь".to_owned(),
            color: GroupColor::Gold,
            parent_id: None,
            hidden: false,
            locked: false,
        }],
    }
}

fn image_asset(id: &str, data_url: &str) -> ImageAsset {
    ImageAsset {
        id: AssetId::from(id),
        content_hash: String::new(),
        original_data_url: data_url.to_owned(),
        avif_data_url: None,
        width: 3,
        height: 2,
        thumbnail: None,
        status: AssetStatus::Pending,
    }
}

fn png_asset(id: &str, width: u32, height: u32) -> ImageAsset {
    let mut asset = image_asset(id, &png_data_url_with_size(width, height));
    asset.width = width;
    asset.height = height;
    asset
}

fn poll_until_done(ctx: &Context, cache: &mut TextureCache) -> usize {
    let mut uploaded = 0;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        uploaded += cache.poll(ctx);
        if cache.pending_count() == 0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "background texture decode timed out"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    uploaded
}

#[test]
fn font_size_is_base_times_zoom() {
    assert_close(font_size(16.0, 0.35), 5.6, 1e-4);
    assert_close(font_size(16.0, 1.0), 16.0, 1e-4);
    assert_close(font_size(16.0, 2.2), 35.2, 1e-4);
    assert_close(font_size(12.0, 0.35), 4.2, 1e-4);
    assert_close(font_size(11.5, 2.2), 25.3, 1e-4);
    assert_eq!(font_size(0.0, 2.0), 0.0);

    let style = TextStyle::new(FontRole::SerifBold, 16.0, 1.25, 0.02, false);
    assert_close(style.font_size(2.2), 35.2, 1e-4);
    assert_close(style.line_height_px(2.2), 35.2 * 1.25, 1e-3);
    assert_close(style.tracking_px(2.2), style.font_size(2.2) * 0.02, 1e-4);
    let font_id = style.font_id(2.2);
    assert_close(font_id.size, 35.2, 1e-4);
    assert_eq!(font_id.family, FontRole::SerifBold.family());
    assert_eq!(style.font_id(0.0).size, 0.5);

    let format = style.format(1.0, Color32::WHITE);
    assert_eq!(format.extra_letter_spacing, style.tracking_px(1.0));
    assert_eq!(format.line_height, Some(style.line_height_px(1.0)));
}

#[test]
fn text_roles_expose_expected_fonts_and_sizes() {
    let title = TextRole::LocationTitle.style();
    assert_eq!(title.role, FontRole::SerifBold);
    assert_eq!(title.base_size, 16.0);
    assert!(!title.uppercase);
    let description = TextRole::LocationDescription.style();
    assert_eq!(description.role, FontRole::Sans);
    assert_eq!(description.base_size, 11.5);
    let note_title = TextRole::NoteTitle.style();
    assert_eq!(note_title.role, FontRole::SansBold);
    assert_eq!(note_title.base_size, 12.5);
    let body = TextRole::NoteBody.style();
    assert_eq!(body.role, FontRole::Sans);
    assert_eq!(body.base_size, 12.0);
    assert_eq!(TextRole::NoteFooter.style().role, FontRole::Mono);
    assert_eq!(TextRole::NoteFooter.style().base_size, 10.5);
    let path_name = TextRole::PathName.style();
    assert_eq!(path_name.role, FontRole::SansMedium);
    assert_eq!(path_name.base_size, 12.0);
    assert_eq!(TextRole::PathDuration.style().role, FontRole::SansMedium);
    assert_eq!(TextRole::PathDuration.style().base_size, 12.0);
    let group = TextRole::GroupLabel.style();
    assert_eq!(group.role, FontRole::SansMedium);
    assert_eq!(group.base_size, 10.5);
    assert!(!group.uppercase);
    let badge = TextRole::Badge.style();
    assert_eq!(badge.role, FontRole::MonoBold);
    assert_eq!(badge.base_size, 10.0);
    let coords = TextRole::Coordinates.style();
    assert_eq!(coords.role, FontRole::Mono);
    assert_eq!(coords.base_size, 11.5);

    let font_id = TextRole::LocationTitle.font_id(2.0);
    assert_eq!(font_id.size, 32.0);
    assert_eq!(font_id.family, FontRole::SerifBold.family());
}

#[test]
fn layout_measure_and_paint_text_work_headless() {
    let ctx = headless_ctx();
    let mut zoom1_width = 0.0;
    let mut zoom2_width = 0.0;

    run_ui_cleared(&ctx, input(), |ui| {
        let style = TextRole::NoteTitle.style();
        let single = measure_text(ui.ctx(), "Старый перевал", style, 1.0, TextWrap::none());
        assert!(single.x > 0.0 && single.y > 0.0);
        let doubled = measure_text(ui.ctx(), "Старый перевал", style, 2.0, TextWrap::none());
        assert!(
            (doubled.x - single.x * 2.0).abs() <= single.x * 0.05 + 1.0,
            "text width must scale with zoom: {} vs {}",
            doubled.x,
            single.x
        );
        assert!(
            (doubled.y - single.y * 2.0).abs() <= single.y * 0.05 + 1.0,
            "text height must scale with zoom: {} vs {}",
            doubled.y,
            single.y
        );
        zoom1_width = single.x;
        zoom2_width = doubled.x;

        let galley = layout_text(
            ui.ctx(),
            "Старый перевал",
            style,
            1.0,
            Color32::WHITE,
            TextWrap::none(),
        );
        assert_eq!(galley.text(), "Старый перевал");
        assert!((galley.size().x - single.x).abs() <= 1e-3);
        assert!((galley.size().y - single.y).abs() <= 1e-3);

        let painter = ui.painter().clone();
        let rect = paint_text(
            &painter,
            Pos2::new(10.0, 20.0),
            "Старый перевал",
            style,
            1.0,
            Color32::WHITE,
        );
        assert_eq!(rect.min, Pos2::new(10.0, 20.0));
        assert!((rect.width() - single.x).abs() <= 1e-3);
        assert!((rect.height() - single.y).abs() <= 1e-3);

        let label = layout_text(
            ui.ctx(),
            "Атлас",
            TextRole::GroupLabel.style(),
            1.0,
            Color32::WHITE,
            TextWrap::none(),
        );
        assert!(!TextRole::GroupLabel.style().uppercase);
        assert_eq!(label.text(), "Атлас");

        let body = TextRole::NoteBody.style();
        let long = "Очень длинная подпись пути для проверки переноса слов";
        let no_wrap = measure_text(ui.ctx(), long, body, 1.0, TextWrap::none());
        let wrapped = measure_text(ui.ctx(), long, body, 1.0, TextWrap::width(90.0));
        assert!(
            wrapped.x <= 90.5,
            "wrapped text width {} must fit into 90 px",
            wrapped.x
        );
        assert!(
            wrapped.y > no_wrap.y,
            "wrapped text must occupy more vertical space"
        );

        let clamped = layout_text(
            ui.ctx(),
            long,
            body,
            1.0,
            Color32::WHITE,
            TextWrap::clamped(90.0, 2),
        );
        assert!(
            clamped.rows.len() <= 2,
            "clamped text must have at most two rows, got {}",
            clamped.rows.len()
        );
        assert!(clamped.elided, "long clamped text must be elided");

        let painted = paint_text_wrapped(
            &painter,
            Pos2::new(5.0, 6.0),
            long,
            body,
            1.0,
            Color32::WHITE,
            TextWrap::width(90.0),
        );
        assert_eq!(painted.min, Pos2::new(5.0, 6.0));
        assert!(painted.width() <= 90.5);
        assert!(painted.height() > no_wrap.y);
    });

    assert!(zoom1_width > 0.0);
    assert!(zoom2_width > zoom1_width);
}

#[test]
fn texture_byte_size_and_budget_defaults() {
    assert_eq!(TEXTURE_CACHE_BUDGET_BYTES, 256 * 1024 * 1024);
    assert_eq!(TEXTURE_POLL_INTERVAL, Duration::from_millis(30));
    assert_eq!(texture_byte_size(100, 50), 20_000);
    assert_eq!(texture_byte_size(1, 1), 4);
    assert_eq!(texture_byte_size(0, 100), 0);
    assert_eq!(texture_byte_size(usize::MAX, 2), usize::MAX);

    let cache = TextureCache::new();
    assert_eq!(cache.budget_bytes(), TEXTURE_CACHE_BUDGET_BYTES);
    assert!(cache.is_empty());
    assert_eq!(cache.len(), 0);
    assert_eq!(cache.used_bytes(), 0);
    assert_eq!(cache.pending_count(), 0);
    let asset = AssetId::from("asset-a");
    assert!(!cache.contains(TabId::new(1), &asset));
    assert!(cache.peek(TabId::new(1), &asset).is_none());
    assert!(cache.failure(TabId::new(1), &asset).is_none());
    assert!(!cache.is_budget_deferred(TabId::new(1), &asset));
    assert_eq!(TextureCache::with_budget(1234).budget_bytes(), 1234);
    assert_eq!(
        TextureCache::default().budget_bytes(),
        TEXTURE_CACHE_BUDGET_BYTES
    );
}

#[test]
fn texture_cache_inserts_removes_and_clears_per_tab() {
    let ctx = warmed_ctx();
    let tab1 = TabId::new(1);
    let tab2 = TabId::new(2);
    let a = AssetId::from("asset-a");
    let b = AssetId::from("asset-b");
    let mut cache = TextureCache::with_budget(10_000);
    let image = || ColorImage::filled([4, 4], Color32::from_rgb(10, 20, 30));

    assert!(cache.insert(&ctx, tab1, a.clone(), image()).is_some());
    assert!(cache.insert(&ctx, tab1, b.clone(), image()).is_some());
    assert!(cache.insert(&ctx, tab2, a.clone(), image()).is_some());
    assert_eq!(cache.len(), 3);
    assert_eq!(cache.used_bytes(), 3 * 4 * 4 * 4);
    assert!(cache.contains(tab1, &a));
    assert!(cache.contains(tab2, &a));
    assert!(cache.peek(tab1, &a).is_some());

    let mut mutable = TextureCache::with_budget(10_000);
    assert!(mutable.insert(&ctx, tab1, a.clone(), image()).is_some());
    assert!(mutable.get(tab1, &a).is_some());
    assert!(mutable.remove(tab1, &a));
    assert!(!mutable.contains(tab1, &a));
    assert_eq!(mutable.used_bytes(), 0);
    assert!(!mutable.remove(tab1, &a));

    assert_eq!(cache.clear_tab(tab1), 2);
    assert!(!cache.contains(tab1, &a));
    assert!(!cache.contains(tab1, &b));
    assert!(cache.contains(tab2, &a));
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.used_bytes(), 4 * 4 * 4);
    assert_eq!(cache.clear_tab(tab1), 0);
    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.used_bytes(), 0);
    assert!(!cache.contains(tab2, &a));
}

#[test]
fn texture_cache_evicts_least_recently_used_and_stays_within_budget() {
    let ctx = warmed_ctx();
    let tab = TabId::new(1);
    let a = AssetId::from("asset-a");
    let b = AssetId::from("asset-b");
    let c = AssetId::from("asset-c");
    let d = AssetId::from("asset-d");
    let e = AssetId::from("asset-e");
    let mut cache = TextureCache::with_budget(800);
    let image =
        |rgb: (u8, u8, u8)| ColorImage::filled([10, 10], Color32::from_rgb(rgb.0, rgb.1, rgb.2));

    assert!(
        cache
            .insert(&ctx, tab, a.clone(), image((255, 0, 0)))
            .is_some()
    );
    assert!(
        cache
            .insert(&ctx, tab, b.clone(), image((0, 255, 0)))
            .is_some()
    );
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.used_bytes(), 800);

    assert!(
        cache
            .insert(&ctx, tab, c.clone(), image((0, 0, 255)))
            .is_some()
    );
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.used_bytes(), 800);
    assert!(!cache.contains(tab, &a), "oldest texture A must be evicted");
    assert!(cache.contains(tab, &b));
    assert!(cache.contains(tab, &c));

    // peek must not refresh the LRU position: B is now the oldest.
    assert!(cache.peek(tab, &b).is_some());
    assert!(
        cache
            .insert(&ctx, tab, d.clone(), image((1, 2, 3)))
            .is_some()
    );
    assert!(!cache.contains(tab, &b), "peek must not refresh LRU order");
    assert!(cache.contains(tab, &c));
    assert!(cache.contains(tab, &d));

    // get refreshes the LRU position: C is touched, so D becomes the oldest.
    assert!(cache.get(tab, &c).is_some());
    assert!(
        cache
            .insert(&ctx, tab, e.clone(), image((4, 5, 6)))
            .is_some()
    );
    assert!(!cache.contains(tab, &d), "get must refresh LRU order");
    assert!(cache.contains(tab, &c));
    assert!(cache.contains(tab, &e));
    assert!(cache.used_bytes() <= cache.budget_bytes());

    let mut churn = TextureCache::with_budget(1000);
    for index in 0..8u8 {
        let asset = AssetId::from(format!("asset-{index}"));
        let _ = churn.insert(
            &ctx,
            tab,
            asset,
            ColorImage::filled([10, 10], Color32::from_rgb(index, 0, 0)),
        );
        assert!(
            churn.used_bytes() <= churn.budget_bytes(),
            "used_bytes must never exceed the budget"
        );
        assert!(churn.len() <= 2);
    }
    assert_eq!(churn.len(), 2);
    assert_eq!(churn.used_bytes(), 800);
    assert!(churn.contains(tab, &AssetId::from("asset-7")));
    assert!(churn.contains(tab, &AssetId::from("asset-6")));
}

#[test]
fn texture_cache_prefers_visible_textures_when_evicting() {
    let ctx = warmed_ctx();
    let tab = TabId::new(1);
    let a = AssetId::from("asset-a");
    let b = AssetId::from("asset-b");
    let c = AssetId::from("asset-c");
    let image = |color: Color32| ColorImage::filled([10, 10], color);

    let mut cache = TextureCache::with_budget(800);
    cache.begin_frame();
    assert!(
        cache
            .insert(&ctx, tab, a.clone(), image(Color32::RED))
            .is_some()
    );
    assert!(
        cache
            .insert(&ctx, tab, b.clone(), image(Color32::GREEN))
            .is_some()
    );
    cache.mark_visible(tab, &a);
    assert!(
        cache
            .insert(&ctx, tab, c.clone(), image(Color32::BLUE))
            .is_some()
    );
    assert!(cache.contains(tab, &a), "visible A must survive eviction");
    assert!(
        !cache.contains(tab, &b),
        "invisible B must be evicted first"
    );
    assert!(cache.contains(tab, &c));
    assert_eq!(cache.used_bytes(), 800);

    // A newly inserted texture that is already marked visible competes with
    // visible textures only: the oldest visible one (A) is evicted.
    let mut all_visible = TextureCache::with_budget(800);
    all_visible.begin_frame();
    assert!(
        all_visible
            .insert(&ctx, tab, a.clone(), image(Color32::RED))
            .is_some()
    );
    all_visible.mark_visible(tab, &a);
    assert!(
        all_visible
            .insert(&ctx, tab, b.clone(), image(Color32::GREEN))
            .is_some()
    );
    all_visible.mark_visible(tab, &b);
    all_visible.mark_visible(tab, &c);
    assert!(
        all_visible
            .insert(&ctx, tab, c.clone(), image(Color32::BLUE))
            .is_some()
    );
    assert!(
        !all_visible.contains(tab, &a),
        "oldest visible texture must be evicted"
    );
    assert!(all_visible.contains(tab, &b));
    assert!(all_visible.contains(tab, &c));
    assert_eq!(all_visible.used_bytes(), 800);

    // An invisible insertion over a visible texture is rejected (evicted immediately).
    let mut protected = TextureCache::with_budget(400);
    protected.begin_frame();
    assert!(
        protected
            .insert(&ctx, tab, a.clone(), image(Color32::RED))
            .is_some()
    );
    protected.mark_visible(tab, &a);
    assert!(
        protected
            .insert(&ctx, tab, b.clone(), image(Color32::GREEN))
            .is_none()
    );
    assert!(protected.contains(tab, &a));
    assert!(!protected.contains(tab, &b));
    assert_eq!(protected.used_bytes(), 400);
}

#[test]
fn texture_cache_rejects_oversized_and_invalid_images_with_failures() {
    let ctx = warmed_ctx();
    let tab = TabId::new(1);
    let big = AssetId::from("asset-big");
    let mut tiny = TextureCache::with_budget(100);
    assert!(
        tiny.insert(
            &ctx,
            tab,
            big.clone(),
            ColorImage::filled([10, 10], Color32::WHITE)
        )
        .is_none()
    );
    assert!(!tiny.contains(tab, &big));
    assert_eq!(tiny.len(), 0);
    assert_eq!(tiny.used_bytes(), 0);

    let over = AssetId::from("asset-over");
    assert!(!tiny.insert_decoded(
        &ctx,
        tab,
        over.clone(),
        DecodedImage::new(10, 10, vec![0; 400])
    ));
    assert!(
        tiny.failure(tab, &over)
            .is_some_and(|message| message.contains("бюджет"))
    );
    assert!(!tiny.contains(tab, &over));

    let mut cache = TextureCache::with_budget(1000);
    let ok = AssetId::from("asset-ok");
    assert!(cache.insert_decoded(
        &ctx,
        tab,
        ok.clone(),
        DecodedImage::new(10, 10, vec![7; 400])
    ));
    assert!(cache.contains(tab, &ok));
    assert_eq!(cache.used_bytes(), 400);

    let bad = AssetId::from("asset-bad");
    assert!(!cache.insert_decoded(&ctx, tab, bad.clone(), DecodedImage::new(2, 2, vec![0; 3])));
    assert!(
        cache
            .failure(tab, &bad)
            .is_some_and(|message| message.contains("размер"))
    );
    assert!(!cache.contains(tab, &bad));
    assert!(!cache.insert_decoded(
        &ctx,
        tab,
        AssetId::from("asset-zero"),
        DecodedImage::new(0, 0, Vec::new())
    ));

    // A successful insertion for the same key clears the stored failure.
    assert!(cache.insert_decoded(&ctx, tab, bad.clone(), DecodedImage::new(2, 2, vec![0; 16])));
    assert_eq!(cache.failure(tab, &bad), None);
    assert!(cache.contains(tab, &bad));
    assert_eq!(cache.used_bytes(), 416);

    // A request whose asset estimate alone exceeds the budget fails immediately
    // and is not counted as pending or budget-deferred.
    let huge_id = AssetId::from("asset-huge-request");
    let huge_asset = png_asset("asset-huge-request", 10, 10);
    tiny.begin_frame();
    tiny.request(tab, &huge_id, &huge_asset);
    assert_eq!(tiny.pending_count(), 0);
    assert!(!tiny.is_pending(tab, &huge_id));
    assert!(!tiny.is_budget_deferred(tab, &huge_id));
    assert!(
        tiny.failure(tab, &huge_id)
            .is_some_and(|message| message.contains("бюджет"))
    );
}

#[test]
fn texture_cache_request_decodes_in_background_and_handles_failures() {
    let ctx = warmed_ctx();
    let tab = TabId::new(1);
    let mut cache = TextureCache::with_budget(1_000_000);
    let asset_id = AssetId::from("asset-png");
    let asset = image_asset("asset-png", &png_data_url());
    cache.begin_frame();
    cache.request(tab, &asset_id, &asset);
    assert_eq!(cache.pending_count(), 1);
    assert!(cache.is_pending(tab, &asset_id));
    assert!(!cache.contains(tab, &asset_id));
    assert!(cache.failure(tab, &asset_id).is_none());

    let uploaded = poll_until_done(&ctx, &mut cache);
    assert_eq!(uploaded, 1, "valid PNG must be decoded and uploaded");
    assert!(!cache.is_pending(tab, &asset_id));
    assert!(cache.contains(tab, &asset_id));
    assert_eq!(cache.used_bytes(), 3 * 2 * 4);
    assert!(cache.failure(tab, &asset_id).is_none());
    assert!(cache.peek(tab, &asset_id).is_some());

    // Requesting an already loaded texture does not spawn new work.
    cache.begin_frame();
    cache.request(tab, &asset_id, &asset);
    assert_eq!(cache.pending_count(), 0);
    assert_eq!(cache.poll(&ctx), 0);

    let broken_id = AssetId::from("asset-broken");
    let broken = image_asset("asset-broken", "data:image/png;base64,bm90IGEgcG5n");
    cache.request(tab, &broken_id, &broken);
    assert_eq!(cache.pending_count(), 1);
    let uploaded = poll_until_done(&ctx, &mut cache);
    assert_eq!(uploaded, 0);
    assert!(!cache.contains(tab, &broken_id));
    assert!(
        cache
            .failure(tab, &broken_id)
            .is_some_and(|message| !message.is_empty())
    );
    cache.request(tab, &broken_id, &broken);
    assert_eq!(
        cache.pending_count(),
        0,
        "a failed decode must not be restarted"
    );

    let empty_id = AssetId::from("asset-empty");
    let empty = image_asset("asset-empty", "");
    cache.request(tab, &empty_id, &empty);
    assert_eq!(cache.pending_count(), 0);
    assert!(
        cache
            .failure(tab, &empty_id)
            .is_some_and(|message| message.contains("data URL"))
    );
}

#[test]
fn texture_cache_ignores_late_results_for_a_cleared_tab() {
    let ctx = warmed_ctx();
    let tab = TabId::new(7);
    let asset_id = AssetId::from("asset-late");
    let asset = image_asset("asset-late", &png_data_url());
    let mut cache = TextureCache::with_budget(1_000_000);
    cache.begin_frame();
    cache.request(tab, &asset_id, &asset);
    assert_eq!(cache.pending_count(), 1);
    assert_eq!(cache.clear_tab(tab), 0);
    assert_eq!(cache.pending_count(), 0);
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(
        cache.poll(&ctx),
        0,
        "late results of a closed tab must be ignored"
    );
    assert!(!cache.contains(tab, &asset_id));
    assert_eq!(cache.used_bytes(), 0);
    assert_eq!(cache.len(), 0);
}

#[test]
fn texture_cache_poll_requests_repaint_only_while_pending() {
    let ctx = quiescent_ctx();
    let tab = TabId::new(1);
    let asset_id = AssetId::from("asset-slow");
    let mut cache = TextureCache::with_budget(1_000_000);

    // Empty cache: nothing is pending, so poll must not schedule a repaint.
    let (uploaded, repaint_delay) = run_ui_with_repaint(&ctx, input(), |ui| cache.poll(ui.ctx()));
    assert_eq!(uploaded, 0);
    assert_eq!(repaint_delay, Duration::MAX);
    assert!(!ctx.has_requested_repaint());

    // A large valid-base64 payload keeps the worker busy while poll runs in the
    // same frame; the pending decode must schedule a repaint after the poll interval.
    let payload = "A".repeat(4 * 1024 * 1024);
    let slow = image_asset("asset-slow", &format!("data:image/png;base64,{payload}"));
    let (uploaded, repaint_delay) = run_ui_with_repaint(&ctx, input(), |ui| {
        cache.begin_frame();
        cache.request(tab, &asset_id, &slow);
        cache.poll(ui.ctx())
    });
    assert_eq!(uploaded, 0);
    assert_eq!(
        cache.pending_count(),
        1,
        "the slow payload must still be pending during the same-frame poll"
    );
    assert_eq!(TEXTURE_POLL_INTERVAL, Duration::from_millis(30));
    assert_eq!(repaint_delay, TEXTURE_POLL_INTERVAL);
    assert!(ctx.has_requested_repaint());

    // Once the worker finishes, the next poll has nothing pending and stops
    // requesting repaints (the failed key is not counted as pending).
    poll_until_done(&ctx, &mut cache);
    assert_eq!(cache.pending_count(), 0);
    let (uploaded, repaint_delay) = run_ui_with_repaint(&ctx, input(), |ui| cache.poll(ui.ctx()));
    assert_eq!(uploaded, 0);
    assert_eq!(repaint_delay, Duration::MAX);
    assert!(!ctx.has_requested_repaint());
}

#[test]
fn texture_cache_defers_visible_textures_over_budget_and_retries_when_budget_frees() {
    let ctx = warmed_ctx();
    let tab = TabId::new(1);
    let a = AssetId::from("asset-a");
    let b = AssetId::from("asset-b");
    let c = AssetId::from("asset-c");
    let image = || ColorImage::filled([10, 10], Color32::from_rgb(10, 20, 30));
    let asset_a = png_asset("asset-a", 10, 10);
    let asset_b = png_asset("asset-b", 10, 10);
    let asset_c = png_asset("asset-c", 10, 10);
    // Each 10×10 texture is estimated at 400 bytes; two fit into the 800-byte budget.
    let mut cache = TextureCache::with_budget(800);
    cache.begin_frame();
    cache.mark_visible(tab, &a);
    assert!(cache.insert(&ctx, tab, a.clone(), image()).is_some());
    cache.mark_visible(tab, &b);
    assert!(cache.insert(&ctx, tab, b.clone(), image()).is_some());
    assert_eq!(cache.used_bytes(), 800);
    assert!(!cache.is_budget_deferred(tab, &a));
    assert!(!cache.is_budget_deferred(tab, &c));

    // C is visible too, so decoding it exceeds the budget and evicts the oldest visible texture A.
    cache.mark_visible(tab, &c);
    cache.request(tab, &c, &asset_c);
    assert_eq!(cache.pending_count(), 1);
    assert_eq!(poll_until_done(&ctx, &mut cache), 1);
    assert!(cache.contains(tab, &c));
    assert!(cache.contains(tab, &b));
    assert!(!cache.contains(tab, &a));
    assert_eq!(cache.used_bytes(), 800);
    assert!(cache.is_budget_deferred(tab, &a));

    // On the next frames A stays visible but deferred: request must not enqueue it again.
    for _ in 0..3 {
        cache.begin_frame();
        cache.mark_visible(tab, &a);
        cache.mark_visible(tab, &b);
        cache.mark_visible(tab, &c);
        cache.request(tab, &a, &asset_a);
        cache.request(tab, &b, &asset_b);
        cache.request(tab, &c, &asset_c);
        assert_eq!(cache.poll(&ctx), 0);
        assert_eq!(
            cache.pending_count(),
            0,
            "deferred key must not be re-requested every frame"
        );
        assert!(!cache.is_pending(tab, &a));
        assert!(cache.is_budget_deferred(tab, &a));
        assert_eq!(cache.used_bytes(), 800);
    }

    // Freeing budget space (removing B) lets the deferred A be decoded again.
    assert!(cache.remove(tab, &b));
    cache.begin_frame();
    cache.mark_visible(tab, &a);
    cache.mark_visible(tab, &c);
    cache.request(tab, &a, &asset_a);
    assert_eq!(cache.pending_count(), 1);
    assert!(cache.is_pending(tab, &a));
    assert!(!cache.is_budget_deferred(tab, &a));
    assert_eq!(poll_until_done(&ctx, &mut cache), 1);
    assert!(cache.contains(tab, &a));
    assert!(cache.contains(tab, &c));
    assert!(!cache.contains(tab, &b));
    assert!(!cache.is_budget_deferred(tab, &a));
    assert_eq!(cache.used_bytes(), 800);
}

#[test]
fn texture_cache_defers_over_budget_visible_set_until_visibility_shrinks() {
    let ctx = warmed_ctx();
    let tab = TabId::new(1);
    let a = AssetId::from("asset-a");
    let b = AssetId::from("asset-b");
    let c = AssetId::from("asset-c");
    let image = || ColorImage::filled([10, 10], Color32::from_rgb(30, 40, 50));
    let asset_a = png_asset("asset-a", 10, 10);
    let asset_c = png_asset("asset-c", 10, 10);
    let mut cache = TextureCache::with_budget(800);
    cache.begin_frame();
    cache.mark_visible(tab, &a);
    assert!(cache.insert(&ctx, tab, a.clone(), image()).is_some());
    cache.mark_visible(tab, &b);
    assert!(cache.insert(&ctx, tab, b.clone(), image()).is_some());

    cache.mark_visible(tab, &c);
    cache.request(tab, &c, &asset_c);
    assert_eq!(poll_until_done(&ctx, &mut cache), 1);
    assert!(!cache.contains(tab, &a));
    assert!(cache.is_budget_deferred(tab, &a));
    assert_eq!(cache.used_bytes(), 800);

    // Still all three visible: A remains deferred and is not re-queued.
    cache.begin_frame();
    cache.mark_visible(tab, &a);
    cache.mark_visible(tab, &b);
    cache.mark_visible(tab, &c);
    cache.request(tab, &a, &asset_a);
    assert_eq!(cache.pending_count(), 0);
    assert!(cache.is_budget_deferred(tab, &a));

    // B leaves the visible area; the visible working set is now C + A = 800 bytes.
    cache.begin_frame();
    cache.mark_visible(tab, &a);
    cache.mark_visible(tab, &c);
    cache.request(tab, &a, &asset_a);
    assert_eq!(cache.pending_count(), 1);
    assert!(!cache.is_budget_deferred(tab, &a));
    assert_eq!(poll_until_done(&ctx, &mut cache), 1);
    assert!(cache.contains(tab, &a));
    assert!(cache.contains(tab, &c));
    assert!(
        !cache.contains(tab, &b),
        "invisible B must be evicted before visible A"
    );
    assert!(!cache.is_budget_deferred(tab, &a));
    assert_eq!(cache.used_bytes(), 800);
}

#[test]
fn z_order_sorts_by_z_index_with_stable_tie_break() {
    let mut project = demo_project();
    project.locations[0].z_index = 5;
    project.locations[1].z_index = 0;
    project.notes[0].z_index = 5;
    project.notes[1].z_index = 0;
    project.paths[0].z_index = 5;
    project.paths[1].z_index = 0;
    project.paths.truncate(2);

    let order = z_order(&project);
    assert_eq!(
        order,
        vec![
            CanvasObjectId::Location(LocationId::from("loc-b")),
            CanvasObjectId::Note(NoteId::from("note-2")),
            CanvasObjectId::Path(PathId::from("way-flex")),
            CanvasObjectId::Location(LocationId::from("loc-a")),
            CanvasObjectId::Note(NoteId::from("note-1")),
            CanvasObjectId::Path(PathId::from("way-curved")),
        ]
    );
    assert_eq!(z_order(&Project::default()), Vec::new());
}

#[test]
fn draft_path_constructors_set_targets() {
    let from = AnchorId::from("pin-a");
    let to = AnchorId::from("pin-b");
    let to_anchor = DraftPath::to_anchor(from.clone(), to.clone());
    assert_eq!(to_anchor.from, from);
    assert_eq!(to_anchor.to_anchor, Some(to));
    assert_eq!(to_anchor.cursor_world, None);

    let cursor = DraftPath::to_cursor(from.clone(), [120.0, 80.0]);
    assert_eq!(cursor.from, from);
    assert_eq!(cursor.to_anchor, None);
    assert_eq!(cursor.cursor_world, Some([120.0, 80.0]));
    assert_ne!(to_anchor, cursor);
}

#[test]
fn overlay_apply_selection_maps_every_selection_kind() {
    let project = demo_project();
    let loc_a = LocationId::from("loc-a");
    let note_1 = NoteId::from("note-1");
    let way_curved = PathId::from("way-curved");
    let pin_a = AnchorId::from("pin-a");
    let grp_1 = GroupId::from("grp-1");
    let mut overlay = CanvasOverlay::new();
    assert!(overlay.selected_locations.is_empty());

    overlay.apply_selection(&Selection::Location(loc_a.clone()), &project);
    assert_eq!(overlay.selected_locations, HashSet::from([loc_a.clone()]));
    assert!(overlay.selected_notes.is_empty());
    assert_eq!(overlay.selected_path, None);
    assert_eq!(overlay.selected_anchor, None);
    assert_eq!(overlay.selected_group, None);
    assert!(!overlay.multi_select);

    overlay.apply_selection(&Selection::Note(note_1.clone()), &project);
    assert!(overlay.selected_locations.is_empty());
    assert_eq!(overlay.selected_notes, HashSet::from([note_1.clone()]));

    overlay.apply_selection(&Selection::Path(way_curved.clone()), &project);
    assert_eq!(overlay.selected_path, Some(way_curved.clone()));
    assert!(overlay.selected_locations.is_empty());

    overlay.apply_selection(&Selection::Anchor(pin_a.clone()), &project);
    assert_eq!(overlay.selected_anchor, Some(pin_a.clone()));
    assert_eq!(overlay.selected_locations, HashSet::from([loc_a.clone()]));
    assert_eq!(overlay.selected_path, None);

    overlay.apply_selection(&Selection::Group(grp_1.clone()), &project);
    assert_eq!(overlay.selected_group, Some(grp_1.clone()));
    assert!(overlay.selected_locations.is_empty());
    assert!(overlay.selected_notes.is_empty());
    assert_eq!(overlay.selected_anchor, None);
    assert!(!overlay.multi_select);

    let blocks = HashSet::from([
        BlockRef::Location(loc_a.clone()),
        BlockRef::Note(note_1.clone()),
    ]);
    overlay.apply_selection(&Selection::Multi(blocks), &project);
    assert!(overlay.multi_select);
    assert_eq!(overlay.selected_locations, HashSet::from([loc_a]));
    assert_eq!(overlay.selected_notes, HashSet::from([note_1]));
    assert_eq!(overlay.selected_group, None);

    overlay.apply_selection(&Selection::None, &project);
    assert!(overlay.selected_locations.is_empty());
    assert!(overlay.selected_notes.is_empty());
    assert_eq!(overlay.selected_path, None);
    assert_eq!(overlay.selected_anchor, None);
    assert_eq!(overlay.selected_group, None);
    assert!(!overlay.multi_select);
}

#[test]
fn render_canvas_draws_all_object_kinds_headless_and_reports_frame_info() {
    let ctx = headless_ctx();
    let project = demo_project();
    let tab_id = TabId::new(1);
    let asset_a = AssetId::from("asset-a");
    let mut assets = AssetStore::default();
    assets.insert(asset_a.clone(), image_asset("asset-a", ""));
    let mut textures = TextureCache::with_budget(1_000_000);
    assert!(textures.insert_decoded(
        &ctx,
        tab_id,
        asset_a.clone(),
        DecodedImage::new(2, 2, [200, 80, 40, 255].repeat(4)),
    ));

    let camera = Camera::default();
    let viewport = Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0));
    let expected_order = z_order(&project);

    let mut overlay = CanvasOverlay::new();
    overlay.apply_selection(&Selection::Group(GroupId::from("grp-1")), &project);
    let state = CanvasRenderState::new(&project, &assets, camera, tab_id, &overlay);
    let info = run_frame(&ctx, viewport, &state, &mut textures);
    assert_eq!(info.paint_order, expected_order);
    assert_eq!(info.locations_drawn, 2);
    assert_eq!(info.notes_drawn, 2);
    assert_eq!(info.paths_drawn, 4);
    assert_eq!(info.labels_drawn, 4);
    assert_eq!(info.anchors_drawn, 4);
    assert_eq!(info.waypoints_drawn, 0);
    assert_eq!(info.textures_ready, 1);
    assert_eq!(info.textures_pending, 1);
    assert_eq!(info.group_frames_drawn, 1);
    assert_eq!(info.multi_frames_drawn, 0);

    // Second frame: multi-selection, selected Flex path with default waypoints,
    // hover states, draft path and marquee must all render without panicking.
    let mut overlay = CanvasOverlay::new();
    let blocks = HashSet::from([
        BlockRef::Location(LocationId::from("loc-a")),
        BlockRef::Note(NoteId::from("note-2")),
    ]);
    overlay.apply_selection(&Selection::Multi(blocks), &project);
    overlay.selected_path = Some(PathId::from("way-flex"));
    overlay.hover_location = Some(LocationId::from("loc-a"));
    overlay.hover_note = Some(NoteId::from("note-2"));
    overlay.hover_path = Some(PathId::from("way-curved"));
    overlay.hover_anchor = Some(AnchorId::from("pin-a"));
    overlay.hover_waypoint = Some((PathId::from("way-flex"), 0));
    overlay.hover_resize_handle = Some(LocationId::from("loc-a"));
    overlay.draft = Some(DraftPath::to_cursor(
        AnchorId::from("pin-a"),
        [360.0, 180.0],
    ));
    overlay.marquee = Some(WorldRect::new(0.0, 0.0, 120.0, 90.0));
    overlay.show_resize_handles = true;
    let highlighted = HashSet::from([PathId::from("way-curved")]);
    let state = CanvasRenderState::new(&project, &assets, camera, tab_id, &overlay)
        .with_route_highlight(&highlighted);
    let info = run_frame(&ctx, viewport, &state, &mut textures);
    assert_eq!(info.paint_order, expected_order);
    assert_eq!(info.locations_drawn, 2);
    assert_eq!(info.notes_drawn, 2);
    assert_eq!(info.paths_drawn, 4);
    assert_eq!(info.labels_drawn, 4);
    assert_eq!(info.anchors_drawn, 4);
    assert_eq!(info.waypoints_drawn, 2);
    assert_eq!(info.textures_ready, 1);
    assert_eq!(info.textures_pending, 1);
    assert_eq!(info.group_frames_drawn, 0);
    assert_eq!(info.multi_frames_drawn, 1);
}

#[test]
fn render_canvas_draws_selected_overlapping_objects_and_decorations_headless() {
    let ctx = headless_ctx();
    let tab_id = TabId::new(1);
    let mut project = demo_project();
    // Overlap blocks and paths so selected low-z objects sit under higher-z ones;
    // selection rings/glows must still be drawn in the top overlay without panics.
    project.locations[1].x = 60.0;
    project.locations[1].y = 30.0;
    project.locations[1].z_index = 20;
    project.notes[1].x = 90.0;
    project.notes[1].y = 70.0;
    project.notes[1].z_index = 30;
    project.notes[0].z_index = 40;
    for (index, path) in project.paths.iter_mut().enumerate() {
        path.z_index = 50 + index as i32;
    }
    let mut assets = AssetStore::default();
    let mut textures = TextureCache::with_budget(1_000_000);
    for id in ["asset-a", "asset-b"] {
        let asset_id = AssetId::from(id);
        assets.insert(asset_id.clone(), png_asset(id, 4, 4));
        assert!(textures.insert_decoded(
            &ctx,
            tab_id,
            asset_id,
            DecodedImage::new(4, 4, [180, 90, 40, 255].repeat(16)),
        ));
    }

    let mut overlay = CanvasOverlay::new();
    let blocks = HashSet::from([
        BlockRef::Location(LocationId::from("loc-a")),
        BlockRef::Note(NoteId::from("note-2")),
    ]);
    overlay.apply_selection(&Selection::Multi(blocks), &project);
    overlay.selected_locations.insert(LocationId::from("loc-b"));
    overlay.selected_notes.insert(NoteId::from("note-1"));
    overlay.selected_path = Some(PathId::from("way-flex"));
    overlay.selected_anchor = Some(AnchorId::from("pin-a"));
    overlay.selected_group = Some(GroupId::from("grp-1"));
    overlay.hover_location = Some(LocationId::from("loc-a"));
    overlay.hover_note = Some(NoteId::from("note-1"));
    overlay.hover_path = Some(PathId::from("way-curved"));
    overlay.hover_anchor = Some(AnchorId::from("pin-c"));
    overlay.hover_waypoint = Some((PathId::from("way-flex"), 0));
    overlay.hover_resize_handle = Some(LocationId::from("loc-b"));
    overlay.draft = Some(DraftPath::to_cursor(
        AnchorId::from("pin-a"),
        [420.0, 220.0],
    ));
    overlay.marquee = Some(WorldRect::new(-20.0, -10.0, 240.0, 180.0));
    overlay.show_resize_handles = true;
    let highlighted = HashSet::from([PathId::from("way-curved")]);
    let viewport = Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0));
    for (zoom, offset) in [
        (0.35, [80.0, 60.0]),
        (1.0, [0.0, 0.0]),
        (2.2, [-320.0, -180.0]),
    ] {
        let camera = Camera::new(offset[0], offset[1], zoom);
        let state = CanvasRenderState::new(&project, &assets, camera, tab_id, &overlay)
            .with_route_highlight(&highlighted);
        let info = run_frame(&ctx, viewport, &state, &mut textures);
        assert_eq!(info.locations_drawn, 2);
        assert_eq!(info.notes_drawn, 2);
        assert_eq!(info.paths_drawn, 4);
        assert_eq!(info.labels_drawn, 4);
        assert_eq!(info.anchors_drawn, 4);
        assert_eq!(info.waypoints_drawn, 2);
        assert_eq!(info.textures_ready, 2);
        assert_eq!(info.textures_pending, 0);
        assert_eq!(info.group_frames_drawn, 1);
        assert_eq!(info.multi_frames_drawn, 1);
    }
}

#[test]
fn layout_canvas_labels_places_free_non_overlapping_labels() {
    let ctx = headless_ctx();
    let project = demo_project();
    let labels = run_ui_cleared(&ctx, input(), |ui| layout_canvas_labels(ui.ctx(), &project));
    assert_eq!(labels.len(), project.paths.len());
    let obstacles = label_obstacles(&project);
    for label in &labels {
        assert!(
            label.is_free(),
            "label {:?} must be free, overlap_area = {}",
            label.path_id,
            label.overlap_area
        );
        assert_eq!(label.overlap_area, 0.0);
        assert!(label.size[0] > 0.0 && label.size[1] > 0.0);
        assert!((label.rect.width - label.size[0]).abs() <= 1e-3);
        assert!((label.rect.height - label.size[1]).abs() <= 1e-3);
        for obstacle in &obstacles {
            assert_eq!(
                label.rect.overlap_area(obstacle, 0.0),
                0.0,
                "label {:?} must not overlap a card or note",
                label.path_id
            );
        }
    }
    for (index, first) in labels.iter().enumerate() {
        for second in labels.iter().skip(index + 1) {
            assert_eq!(
                first.rect.overlap_area(&second.rect, 0.0),
                0.0,
                "labels {:?} and {:?} must not overlap",
                first.path_id,
                second.path_id
            );
        }
    }
    for location in &project.locations {
        for anchor in &location.anchors {
            assert!(anchor_world_pos_by_id(&project, &anchor.id).is_some());
        }
    }
}

// ----------------------------------------------------------------------
// Task 10: контекстные меню (чистая модель, клавиатура, геометрия)
// ----------------------------------------------------------------------

use crate::app::actions::{self, ZOrderCommand};
use crate::app::tab::AtlasTab;
use crate::canvas::context_menu::{
    CONTEXT_HEADER_HEIGHT, CONTEXT_ITEM_HEIGHT, CONTEXT_MENU_PADDING, CONTEXT_MENU_WIDTH,
    CONTEXT_SECTION_HEIGHT, CONTEXT_SEPARATOR_HEIGHT, ContextCommand, ContextMenuItem,
    ContextMenuItemKind, ContextMenuModel, ContextMenuState, ContextTarget, MenuKeyAction,
    clamp_menu_pos, context_menu_for, context_menu_height, menu_key_action, menu_window,
};
use egui::{Key, pos2};

fn menu_tab(project: Project) -> AtlasTab {
    AtlasTab::with_project(TabId::new(1), project)
}

fn menu_index(model: &ContextMenuModel, label: &str) -> usize {
    model
        .items
        .iter()
        .position(|item| item.label == label)
        .unwrap_or_else(|| {
            let labels: Vec<&str> = model.items.iter().map(|item| item.label.as_str()).collect();
            panic!("menu must contain item {label:?}; items: {labels:?}")
        })
}

fn menu_item<'a>(model: &'a ContextMenuModel, label: &str) -> &'a ContextMenuItem {
    &model.items[menu_index(model, label)]
}

fn menu_command(model: &ContextMenuModel, label: &str) -> ContextCommand {
    menu_item(model, label)
        .command
        .clone()
        .expect("menu item must carry a command")
}

fn menu_labels(model: &ContextMenuModel) -> Vec<&str> {
    model
        .items
        .iter()
        .filter(|item| {
            matches!(
                item.kind,
                ContextMenuItemKind::Action | ContextMenuItemKind::Choice
            )
        })
        .map(|item| item.label.as_str())
        .collect()
}

fn menu_choice_labels(model: &ContextMenuModel) -> Vec<&str> {
    model
        .items
        .iter()
        .filter(|item| item.kind == ContextMenuItemKind::Choice)
        .map(|item| item.label.as_str())
        .collect()
}

fn menu_sections(model: &ContextMenuModel) -> Vec<&str> {
    model
        .items
        .iter()
        .filter(|item| item.kind == ContextMenuItemKind::Section)
        .map(|item| item.label.as_str())
        .collect()
}

fn has_bend_items(model: &ContextMenuModel) -> bool {
    model
        .items
        .iter()
        .any(|item| item.label == "Добавить изгиб" || item.label == "Сбросить изгиб")
}

fn project_with_max_groups() -> Project {
    let mut project = demo_project();
    let mut index = 0usize;
    while project.groups.len() < MAX_GROUPS {
        project.groups.push(Group {
            id: GroupId::from(format!("grp-fill-{index}")),
            name: format!("Группа {index}"),
            color: GroupColor::Gold,
            parent_id: None,
            hidden: false,
            locked: false,
        });
        index += 1;
    }
    project
}

fn set_path_waypoints(project: &mut Project, id: &PathId, waypoints: Vec<PathWaypoint>) {
    let path = project
        .paths
        .iter_mut()
        .find(|path| &path.id == id)
        .expect("path must exist");
    path.waypoints = waypoints;
}

fn set_path_routing(project: &mut Project, id: &PathId, routing: PathRouting) {
    let path = project
        .paths
        .iter_mut()
        .find(|path| &path.id == id)
        .expect("path must exist");
    path.routing = routing;
}

#[test]
fn context_menu_location_lists_commands_layer_and_group_actions() {
    let project = demo_project();
    let loc_a = LocationId::from("loc-a");
    let loc_b = LocationId::from("loc-b");
    let note_2 = NoteId::from("note-2");
    let grp_1 = GroupId::from("grp-1");

    let model = context_menu_for(
        &project,
        &ContextTarget::Location(loc_a.clone()),
        &Selection::None,
    );
    assert_eq!(model.target, ContextTarget::Location(loc_a.clone()));
    assert_eq!(model.name, "Старый перевал");
    assert_eq!(
        menu_labels(&model),
        vec![
            "Открыть свойства",
            "Скрыть",
            "Заблокировать",
            "Переименовать",
            "Добавить точку привязки",
            "Наверх",
            "Выше",
            "Ниже",
            "Вниз",
            "Разгруппировать",
            "Удалить локацию",
        ]
    );
    assert_eq!(menu_sections(&model), vec!["Слой", "Группа"]);
    assert_eq!(
        menu_command(&model, "Открыть свойства"),
        ContextCommand::OpenProperties
    );
    assert_eq!(
        menu_command(&model, "Скрыть"),
        ContextCommand::SetLocationHidden(loc_a.clone(), true)
    );
    assert_eq!(
        menu_command(&model, "Заблокировать"),
        ContextCommand::SetLocationLocked(loc_a.clone(), true)
    );
    assert_eq!(
        menu_command(&model, "Переименовать"),
        ContextCommand::RenameLocation(loc_a.clone())
    );
    assert_eq!(
        menu_item(&model, "Переименовать").hint.as_deref(),
        Some("табличка")
    );
    assert_eq!(
        menu_command(&model, "Добавить точку привязки"),
        ContextCommand::AddAnchorMode(loc_a.clone())
    );
    let layer_commands = [
        ("Наверх", ZOrderCommand::BringToFront, "Ctrl+]"),
        ("Выше", ZOrderCommand::BringForward, "]"),
        ("Ниже", ZOrderCommand::SendBackward, "["),
        ("Вниз", ZOrderCommand::SendToBack, "Ctrl+["),
    ];
    for (label, command, hint) in layer_commands {
        let item = menu_item(&model, label);
        assert_eq!(item.kind, ContextMenuItemKind::Action, "{label}");
        assert!(item.enabled, "{label}");
        assert!(!item.active, "{label}");
        assert!(!item.danger, "{label}");
        assert_eq!(
            item.command,
            Some(ContextCommand::ZOrder(command)),
            "{label}"
        );
        assert_eq!(item.hint.as_deref(), Some(hint), "{label}");
    }
    let ungroup = menu_item(&model, "Разгруппировать");
    assert!(ungroup.enabled);
    assert_eq!(
        ungroup.command,
        Some(ContextCommand::Ungroup(grp_1.clone()))
    );
    let delete = menu_item(&model, "Удалить локацию");
    assert!(delete.danger);
    assert!(delete.enabled);
    assert_eq!(
        delete.command,
        Some(ContextCommand::DeleteLocation(loc_a.clone()))
    );
    assert!(
        model.items.iter().all(|item| item.label != "Сгруппировать"),
        "single selection has nothing to group"
    );

    // A standalone location has no group section; the command list stays intact.
    let model = context_menu_for(
        &project,
        &ContextTarget::Location(loc_b.clone()),
        &Selection::Location(loc_b.clone()),
    );
    assert_eq!(model.name, "Северная гавань");
    assert_eq!(menu_sections(&model), vec!["Слой"]);
    assert_eq!(
        menu_labels(&model),
        vec![
            "Открыть свойства",
            "Скрыть",
            "Заблокировать",
            "Переименовать",
            "Добавить точку привязки",
            "Наверх",
            "Выше",
            "Ниже",
            "Вниз",
            "Удалить локацию",
        ]
    );
    assert_eq!(
        menu_command(&model, "Удалить локацию"),
        ContextCommand::DeleteLocation(loc_b.clone())
    );
    assert_eq!(
        menu_command(&model, "Скрыть"),
        ContextCommand::SetLocationHidden(loc_b.clone(), true)
    );
    assert_eq!(
        menu_command(&model, "Заблокировать"),
        ContextCommand::SetLocationLocked(loc_b.clone(), true)
    );
    assert!(
        model
            .items
            .iter()
            .all(|item| item.label != "Разгруппировать" && item.label != "Сгруппировать")
    );

    // A multi selection that includes the clicked location can be grouped.
    let multi = Selection::Multi(HashSet::from([
        BlockRef::Location(loc_b.clone()),
        BlockRef::Note(note_2.clone()),
    ]));
    let model = context_menu_for(&project, &ContextTarget::Location(loc_b.clone()), &multi);
    assert_eq!(menu_sections(&model), vec!["Слой", "Группа"]);
    let group = menu_item(&model, "Сгруппировать");
    assert!(group.enabled);
    assert_eq!(group.command, Some(ContextCommand::GroupSelection));
    assert!(
        model
            .items
            .iter()
            .all(|item| item.label != "Разгруппировать")
    );

    // The group limit disables grouping but keeps the item visible.
    let full = project_with_max_groups();
    let model = context_menu_for(&full, &ContextTarget::Location(loc_b.clone()), &multi);
    let group = menu_item(&model, "Сгруппировать");
    assert!(!group.enabled);
    assert!(!group.is_actionable());
    assert!(
        !model
            .actionable_indices()
            .contains(&menu_index(&model, "Сгруппировать"))
    );
}

#[test]
fn context_menu_anchor_lists_properties_path_and_delete() {
    let project = demo_project();
    let pin_a = AnchorId::from("pin-a");
    let model = context_menu_for(
        &project,
        &ContextTarget::Anchor(pin_a.clone()),
        &Selection::None,
    );
    assert_eq!(model.target, ContextTarget::Anchor(pin_a.clone()));
    assert_eq!(model.name, "Северные ворота");
    assert_eq!(
        menu_labels(&model),
        vec!["Открыть свойства", "Провести путь отсюда", "Удалить точку",]
    );
    assert!(menu_sections(&model).is_empty());
    assert_eq!(model.items[2].kind, ContextMenuItemKind::Separator);
    assert!(model.items[2].command.is_none());
    assert!(!model.items[2].is_actionable());
    assert_eq!(
        menu_command(&model, "Открыть свойства"),
        ContextCommand::OpenProperties
    );
    assert_eq!(
        menu_command(&model, "Провести путь отсюда"),
        ContextCommand::StartPathFrom(pin_a.clone())
    );
    let delete = menu_item(&model, "Удалить точку");
    assert!(delete.danger);
    assert_eq!(
        delete.command,
        Some(ContextCommand::DeleteAnchor(pin_a.clone()))
    );
    assert_eq!(model.actionable_indices(), vec![0, 1, 3]);
    assert_eq!(model.first_actionable(), Some(0));
    assert_eq!(model.last_actionable(), Some(3));
}

#[test]
fn context_menu_path_choices_reflect_shape_routing_and_waypoints() {
    let project = demo_project();
    let curved = PathId::from("way-curved");
    let flex = PathId::from("way-flex");
    let angular = PathId::from("way-angular");
    let around = PathId::from("way-around");

    // Curved + Over: radio choices mark the current shape/routing, no bend commands.
    let model = context_menu_for(
        &project,
        &ContextTarget::Path(curved.clone()),
        &Selection::None,
    );
    assert_eq!(model.name, "Соляной тракт · 2 дня");
    assert_eq!(
        menu_sections(&model),
        vec!["Форма линии", "Прохождение", "Направление", "Слой"]
    );
    assert_eq!(
        menu_choice_labels(&model),
        vec![
            "Изгибистая",
            "Гибкая",
            "Угловая",
            "По картинке",
            "В обход",
            "В одну сторону",
            "В обе стороны",
        ]
    );
    assert_eq!(
        menu_labels(&model),
        vec![
            "Открыть свойства",
            "Скрыть",
            "Заблокировать",
            "Изгибистая",
            "Гибкая",
            "Угловая",
            "По картинке",
            "В обход",
            "В одну сторону",
            "В обе стороны",
            "Развернуть направление",
            "Наверх",
            "Выше",
            "Ниже",
            "Вниз",
            "Удалить путь",
        ]
    );
    for (label, shape, active) in [
        ("Изгибистая", PathShape::Curved, true),
        ("Гибкая", PathShape::Flex, false),
        ("Угловая", PathShape::Angular, false),
    ] {
        let choice = menu_item(&model, label);
        assert_eq!(choice.kind, ContextMenuItemKind::Choice, "{label}");
        assert_eq!(choice.active, active, "{label}");
        assert!(choice.enabled, "{label}");
        assert!(!choice.danger, "{label}");
        assert_eq!(
            choice.command,
            Some(ContextCommand::SetPathShape(curved.clone(), shape)),
            "{label}"
        );
    }
    for (label, routing, active) in [
        ("По картинке", PathRouting::Over, true),
        ("В обход", PathRouting::Around, false),
    ] {
        let choice = menu_item(&model, label);
        assert_eq!(choice.kind, ContextMenuItemKind::Choice, "{label}");
        assert_eq!(choice.active, active, "{label}");
        assert!(choice.enabled, "{label}");
        assert_eq!(
            choice.command,
            Some(ContextCommand::SetPathRouting(curved.clone(), routing)),
            "{label}"
        );
    }
    for (label, bidirectional, active) in [
        ("В одну сторону", false, true),
        ("В обе стороны", true, false),
    ] {
        let choice = menu_item(&model, label);
        assert_eq!(choice.kind, ContextMenuItemKind::Choice, "{label}");
        assert_eq!(choice.active, active, "{label}");
        assert!(choice.enabled, "{label}");
        assert_eq!(
            choice.command,
            Some(ContextCommand::SetPathBidirectional(
                curved.clone(),
                bidirectional
            )),
            "{label}"
        );
    }
    assert_eq!(
        menu_command(&model, "Открыть свойства"),
        ContextCommand::OpenProperties
    );
    assert_eq!(
        menu_command(&model, "Скрыть"),
        ContextCommand::SetPathHidden(curved.clone(), true)
    );
    assert_eq!(
        menu_command(&model, "Заблокировать"),
        ContextCommand::SetPathLocked(curved.clone(), true)
    );
    assert_eq!(
        menu_command(&model, "Развернуть направление"),
        ContextCommand::SwapPathDirection(curved.clone())
    );
    for (label, command) in [
        ("Наверх", ZOrderCommand::BringToFront),
        ("Выше", ZOrderCommand::BringForward),
        ("Ниже", ZOrderCommand::SendBackward),
        ("Вниз", ZOrderCommand::SendToBack),
    ] {
        assert_eq!(
            menu_command(&model, label),
            ContextCommand::ZOrder(command),
            "{label}"
        );
    }
    let delete = menu_item(&model, "Удалить путь");
    assert!(delete.danger);
    assert_eq!(
        delete.command,
        Some(ContextCommand::DeletePath(curved.clone()))
    );
    assert!(
        !has_bend_items(&model),
        "Curved paths never expose bend commands"
    );

    // Flex + Over: the default waypoints count towards the limit, reset needs stored ones.
    let model = context_menu_for(
        &project,
        &ContextTarget::Path(flex.clone()),
        &Selection::None,
    );
    assert_eq!(model.name, "Гибкая тропа · 2 дня");
    assert!(menu_item(&model, "Гибкая").active);
    assert!(!menu_item(&model, "Изгибистая").active);
    assert!(!menu_item(&model, "Угловая").active);
    assert!(menu_item(&model, "По картинке").active);
    assert!(!menu_item(&model, "В обход").active);
    let add = menu_item(&model, "Добавить изгиб");
    assert_eq!(add.kind, ContextMenuItemKind::Action);
    assert!(add.enabled);
    assert!(!add.danger);
    assert_eq!(add.command, Some(ContextCommand::AddWaypoint(flex.clone())));
    let reset = menu_item(&model, "Сбросить изгиб");
    assert!(!reset.enabled, "empty stored waypoints cannot be reset");
    assert!(!reset.is_actionable());
    assert_eq!(
        reset.command,
        Some(ContextCommand::ResetWaypoints(flex.clone()))
    );
    let reset_index = menu_index(&model, "Сбросить изгиб");
    assert!(!model.actionable_indices().contains(&reset_index));

    // Stored waypoints enable reset; reaching MAX_WAYPOINTS disables adding.
    let mut stored = project.clone();
    set_path_waypoints(
        &mut stored,
        &flex,
        vec![
            PathWaypoint {
                along: 0.3,
                across: 0.1,
            };
            3
        ],
    );
    let model = context_menu_for(
        &stored,
        &ContextTarget::Path(flex.clone()),
        &Selection::None,
    );
    assert!(menu_item(&model, "Добавить изгиб").enabled);
    assert!(menu_item(&model, "Сбросить изгиб").enabled);
    assert_eq!(
        menu_command(&model, "Сбросить изгиб"),
        ContextCommand::ResetWaypoints(flex.clone())
    );
    assert!(model.actionable_indices().contains(&reset_index));

    set_path_waypoints(
        &mut stored,
        &flex,
        vec![
            PathWaypoint {
                along: 0.5,
                across: 0.0,
            };
            MAX_WAYPOINTS
        ],
    );
    let model = context_menu_for(
        &stored,
        &ContextTarget::Path(flex.clone()),
        &Selection::None,
    );
    let add = menu_item(&model, "Добавить изгиб");
    assert!(!add.enabled, "MAX_WAYPOINTS reached");
    assert!(!add.is_actionable());
    assert!(menu_item(&model, "Сбросить изгиб").enabled);
    assert!(
        !model
            .actionable_indices()
            .contains(&menu_index(&model, "Добавить изгиб"))
    );

    // Angular + Over: default orthogonal knee counts as two effective waypoints.
    let model = context_menu_for(
        &project,
        &ContextTarget::Path(angular.clone()),
        &Selection::None,
    );
    assert!(menu_item(&model, "Угловая").active);
    assert!(!menu_item(&model, "Гибкая").active);
    assert!(menu_item(&model, "По картинке").active);
    assert_eq!(
        menu_command(&model, "Добавить изгиб"),
        ContextCommand::AddWaypoint(angular.clone())
    );
    assert!(menu_item(&model, "Добавить изгиб").enabled);
    assert!(!menu_item(&model, "Сбросить изгиб").enabled);

    // Around hides bend commands for every shape, including Flex and Angular.
    let model = context_menu_for(
        &project,
        &ContextTarget::Path(around.clone()),
        &Selection::None,
    );
    assert!(menu_item(&model, "Изгибистая").active);
    assert!(menu_item(&model, "В обход").active);
    assert!(!menu_item(&model, "По картинке").active);
    assert!(!has_bend_items(&model));

    let mut routed = project.clone();
    set_path_routing(&mut routed, &flex, PathRouting::Around);
    let model = context_menu_for(
        &routed,
        &ContextTarget::Path(flex.clone()),
        &Selection::None,
    );
    assert!(menu_item(&model, "Гибкая").active);
    assert!(menu_item(&model, "В обход").active);
    assert!(!menu_item(&model, "По картинке").active);
    assert!(
        !has_bend_items(&model),
        "Flex around obstacles has no bend commands"
    );

    set_path_routing(&mut routed, &angular, PathRouting::Around);
    let model = context_menu_for(
        &routed,
        &ContextTarget::Path(angular.clone()),
        &Selection::None,
    );
    assert!(menu_item(&model, "Угловая").active);
    assert!(menu_item(&model, "В обход").active);
    assert!(
        !has_bend_items(&model),
        "Angular around obstacles has no bend commands"
    );
}

#[test]
fn context_menu_note_tone_attachment_and_group_items() {
    let project = demo_project();
    let note_1 = NoteId::from("note-1");
    let note_2 = NoteId::from("note-2");
    let loc_a = LocationId::from("loc-a");
    let loc_b = LocationId::from("loc-b");
    let grp_1 = GroupId::from("grp-1");

    // Attached grouped note: detach + attach choices, current location disabled.
    let model = context_menu_for(
        &project,
        &ContextTarget::Note(note_1.clone()),
        &Selection::Note(note_1.clone()),
    );
    assert_eq!(model.name, "Слух из таверны");
    assert_eq!(
        menu_sections(&model),
        vec![
            "Тон заметки",
            "Прикрепить к локации",
            "Прикрепить к точке",
            "Прикрепить к пути",
            "Прикрепить к группе",
            "Слой",
            "Группа",
        ]
    );
    assert_eq!(
        menu_labels(&model),
        vec![
            "Открыть свойства",
            "Скрыть",
            "Заблокировать",
            "Редактировать заголовок",
            "Пергамент",
            "Ночная",
            "Печать",
            "Отвязать",
            "Старый перевал",
            "Северная гавань",
            "Старый перевал · Северные ворота",
            "Старый перевал · Смотровая площадка",
            "Северная гавань · Рыночная площадь",
            "Северная гавань · Южные ворота",
            "Путь · Соляной тракт",
            "Путь · Гибкая тропа",
            "Путь · Угольный спуск",
            "Путь · Обходной путь",
            "Группа · Северный путь",
            "Наверх",
            "Выше",
            "Ниже",
            "Вниз",
            "Разгруппировать",
            "Удалить заметку",
        ]
    );
    assert_eq!(
        menu_command(&model, "Открыть свойства"),
        ContextCommand::OpenProperties
    );
    assert_eq!(
        menu_command(&model, "Скрыть"),
        ContextCommand::SetNoteHidden(note_1.clone(), true)
    );
    assert_eq!(
        menu_command(&model, "Заблокировать"),
        ContextCommand::SetNoteLocked(note_1.clone(), true)
    );
    assert_eq!(
        menu_command(&model, "Редактировать заголовок"),
        ContextCommand::EditNoteTitle(note_1.clone())
    );
    for (label, tone, active) in [
        ("Пергамент", NoteTone::Parchment, true),
        ("Ночная", NoteTone::Ink, false),
        ("Печать", NoteTone::Wine, false),
    ] {
        let choice = menu_item(&model, label);
        assert_eq!(choice.kind, ContextMenuItemKind::Choice, "{label}");
        assert_eq!(choice.active, active, "{label}");
        assert!(choice.enabled, "{label}");
        assert_eq!(
            choice.command,
            Some(ContextCommand::SetNoteTone(note_1.clone(), tone)),
            "{label}"
        );
    }
    assert_eq!(
        menu_command(&model, "Отвязать"),
        ContextCommand::DetachNote(note_1.clone())
    );
    let current = menu_item(&model, "Старый перевал");
    assert_eq!(current.kind, ContextMenuItemKind::Choice);
    assert!(current.active);
    assert!(!current.enabled, "current attachment location is disabled");
    assert_eq!(
        current.command,
        Some(ContextCommand::AttachNote {
            note_id: note_1.clone(),
            location_id: loc_a.clone(),
        })
    );
    let other = menu_item(&model, "Северная гавань");
    assert!(!other.active);
    assert!(other.enabled);
    assert_eq!(
        other.command,
        Some(ContextCommand::AttachNote {
            note_id: note_1.clone(),
            location_id: loc_b.clone(),
        })
    );
    assert_eq!(
        menu_command(&model, "Разгруппировать"),
        ContextCommand::Ungroup(grp_1.clone())
    );
    let delete = menu_item(&model, "Удалить заметку");
    assert!(delete.danger);
    assert_eq!(
        delete.command,
        Some(ContextCommand::DeleteNote(note_1.clone()))
    );
    assert!(model.items.iter().all(|item| item.label != "Сгруппировать"));

    // Free note: no detach, both locations enabled and inactive.
    let model = context_menu_for(
        &project,
        &ContextTarget::Note(note_2.clone()),
        &Selection::Note(note_2.clone()),
    );
    assert_eq!(model.name, "Тайна обсерватории");
    assert_eq!(
        menu_sections(&model),
        vec![
            "Тон заметки",
            "Прикрепить к локации",
            "Прикрепить к точке",
            "Прикрепить к пути",
            "Прикрепить к группе",
            "Слой",
        ]
    );
    assert!(model.items.iter().all(|item| {
        item.label != "Отвязать" && item.label != "Разгруппировать" && item.label != "Сгруппировать"
    }));
    assert!(menu_item(&model, "Ночная").active);
    assert!(!menu_item(&model, "Пергамент").active);
    assert!(!menu_item(&model, "Печать").active);
    for (label, location_id) in [
        ("Старый перевал", loc_a.clone()),
        ("Северная гавань", loc_b.clone()),
    ] {
        let choice = menu_item(&model, label);
        assert_eq!(choice.kind, ContextMenuItemKind::Choice, "{label}");
        assert!(choice.enabled, "{label}");
        assert!(!choice.active, "{label}");
        assert_eq!(
            choice.command,
            Some(ContextCommand::AttachNote {
                note_id: note_2.clone(),
                location_id,
            }),
            "{label}"
        );
    }
    assert_eq!(
        menu_command(&model, "Удалить заметку"),
        ContextCommand::DeleteNote(note_2.clone())
    );

    // With no locations in the project the attach section disappears entirely.
    let mut no_locations = project.clone();
    no_locations.locations.clear();
    no_locations.paths.clear();
    let free = context_menu_for(
        &no_locations,
        &ContextTarget::Note(note_2.clone()),
        &Selection::Note(note_2.clone()),
    );
    assert_eq!(
        menu_sections(&free),
        vec!["Тон заметки", "Прикрепить к группе", "Слой"]
    );
    assert!(free.items.iter().all(|item| {
        item.label != "Прикрепить к локации"
            && item.label != "Прикрепить к точке"
            && item.label != "Прикрепить к пути"
            && item.label != "Отвязать"
    }));
    assert!(
        free.items
            .iter()
            .any(|item| item.label == "Прикрепить к группе")
    );
    let attached = context_menu_for(
        &no_locations,
        &ContextTarget::Note(note_1.clone()),
        &Selection::Note(note_1.clone()),
    );
    assert!(attached.items.iter().any(|item| item.label == "Отвязать"));
    assert!(
        attached
            .items
            .iter()
            .all(|item| item.label != "Прикрепить к локации"
                && item.label != "Прикрепить к точке"
                && item.label != "Прикрепить к пути")
    );
    assert!(
        attached
            .items
            .iter()
            .any(|item| item.label == "Прикрепить к группе")
    );

    // A multi selection including the note offers grouping next to ungrouping.
    let multi = Selection::Multi(HashSet::from([
        BlockRef::Note(note_1.clone()),
        BlockRef::Note(note_2.clone()),
    ]));
    let model = context_menu_for(&project, &ContextTarget::Note(note_1.clone()), &multi);
    assert_eq!(menu_sections(&model).last(), Some(&"Группа"));
    assert_eq!(
        menu_command(&model, "Сгруппировать"),
        ContextCommand::GroupSelection
    );
    assert!(menu_item(&model, "Сгруппировать").enabled);
    assert_eq!(
        menu_command(&model, "Разгруппировать"),
        ContextCommand::Ungroup(grp_1.clone())
    );
}

#[test]
fn context_menu_group_multi_and_canvas_composition() {
    let project = demo_project();
    let grp_1 = GroupId::from("grp-1");
    let loc_a = LocationId::from("loc-a");
    let loc_b = LocationId::from("loc-b");
    let note_1 = NoteId::from("note-1");
    let note_2 = NoteId::from("note-2");
    let way_curved = PathId::from("way-curved");
    let pin_a = AnchorId::from("pin-a");

    // Group menu.
    let model = context_menu_for(
        &project,
        &ContextTarget::Group(grp_1.clone()),
        &Selection::Group(grp_1.clone()),
    );
    assert_eq!(model.name, "Северный путь");
    assert_eq!(menu_sections(&model), vec!["Слой"]);
    assert_eq!(
        menu_labels(&model),
        vec![
            "Свойства группы",
            "Скрыть",
            "Заблокировать",
            "Переименовать",
            "Наверх",
            "Выше",
            "Ниже",
            "Вниз",
            "Разгруппировать",
        ]
    );
    assert_eq!(
        menu_command(&model, "Свойства группы"),
        ContextCommand::OpenProperties
    );
    assert_eq!(
        menu_command(&model, "Скрыть"),
        ContextCommand::SetGroupHidden(grp_1.clone(), true)
    );
    assert_eq!(
        menu_command(&model, "Заблокировать"),
        ContextCommand::SetGroupLocked(grp_1.clone(), true)
    );
    assert_eq!(
        menu_command(&model, "Переименовать"),
        ContextCommand::RenameGroup(grp_1.clone())
    );
    assert_eq!(
        menu_command(&model, "Разгруппировать"),
        ContextCommand::Ungroup(grp_1.clone())
    );
    assert!(model.items.iter().all(|item| !item.danger));

    // Multi selection whose blocks already share a group: ungroup and regroup.
    let grouped_blocks = vec![
        BlockRef::Location(loc_a.clone()),
        BlockRef::Note(note_1.clone()),
    ];
    let grouped_set: HashSet<BlockRef> = grouped_blocks.clone().into_iter().collect();
    let model = context_menu_for(
        &project,
        &ContextTarget::Multi(grouped_blocks.clone()),
        &Selection::Multi(grouped_set.clone()),
    );
    assert_eq!(model.name, "2 блока");
    assert_eq!(model.target, ContextTarget::Multi(grouped_blocks));
    assert_eq!(menu_sections(&model), vec!["Слой"]);
    assert_eq!(
        menu_labels(&model),
        vec![
            "Открыть свойства",
            "Наверх",
            "Выше",
            "Ниже",
            "Вниз",
            "Разгруппировать",
            "Сгруппировать",
        ]
    );
    assert_eq!(
        menu_command(&model, "Открыть свойства"),
        ContextCommand::OpenProperties
    );
    assert_eq!(
        menu_command(&model, "Разгруппировать"),
        ContextCommand::Ungroup(grp_1.clone())
    );
    assert_eq!(
        menu_command(&model, "Сгруппировать"),
        ContextCommand::GroupSelection
    );
    assert!(menu_item(&model, "Сгруппировать").enabled);

    // Multi of ungrouped blocks: duplicates are removed and blocks are sorted.
    let duplicate_blocks = vec![
        BlockRef::Note(note_2.clone()),
        BlockRef::Location(loc_b.clone()),
        BlockRef::Note(note_2.clone()),
    ];
    let model = context_menu_for(
        &project,
        &ContextTarget::Multi(duplicate_blocks),
        &Selection::None,
    );
    assert_eq!(model.name, "2 блока");
    assert_eq!(
        model.target,
        ContextTarget::Multi(vec![
            BlockRef::Location(loc_b.clone()),
            BlockRef::Note(note_2.clone()),
        ])
    );
    assert!(
        model
            .items
            .iter()
            .all(|item| item.label != "Разгруппировать")
    );
    assert!(menu_item(&model, "Сгруппировать").enabled);

    // Russian pluralisation of the multi-selection header.
    for (count, expected) in [
        (1usize, "1 блок"),
        (2, "2 блока"),
        (3, "3 блока"),
        (4, "4 блока"),
        (5, "5 блоков"),
        (11, "11 блоков"),
        (12, "12 блоков"),
        (14, "14 блоков"),
        (21, "21 блок"),
        (22, "22 блока"),
        (25, "25 блоков"),
        (101, "101 блок"),
        (111, "111 блоков"),
    ] {
        let blocks: Vec<BlockRef> = (0..count)
            .map(|index| BlockRef::Note(NoteId::from(format!("note-ph-{index}"))))
            .collect();
        let model = context_menu_for(&project, &ContextTarget::Multi(blocks), &Selection::None);
        assert_eq!(model.name, expected, "count {count}");
    }

    // Group limit disables grouping in the multi menu and in the canvas menu.
    let full = project_with_max_groups();
    let ungrouped_blocks = vec![
        BlockRef::Location(loc_b.clone()),
        BlockRef::Note(note_2.clone()),
    ];
    let ungrouped_set: HashSet<BlockRef> = ungrouped_blocks.clone().into_iter().collect();
    let ungrouped = Selection::Multi(ungrouped_set);
    let model = context_menu_for(&full, &ContextTarget::Multi(ungrouped_blocks), &ungrouped);
    let group = menu_item(&model, "Сгруппировать");
    assert!(!group.enabled);
    assert!(!group.is_actionable());
    assert!(
        !model
            .actionable_indices()
            .contains(&menu_index(&model, "Сгруппировать"))
    );

    // Canvas menu without selection.
    let world_point = [120.5, -40.25];
    let canvas_target = ContextTarget::Canvas { world: world_point };
    let model = context_menu_for(&project, &canvas_target, &Selection::None);
    assert_eq!(model.target, canvas_target);
    assert_eq!(model.name, "Земли Семи Ветров");
    assert_eq!(
        menu_labels(&model),
        vec![
            "Создать заметку здесь",
            "Добавить изображение",
            "Вписать весь атлас",
            "Масштаб 100%",
        ]
    );
    assert!(menu_sections(&model).is_empty());
    assert_eq!(
        menu_command(&model, "Создать заметку здесь"),
        ContextCommand::CreateNoteAt { world: world_point }
    );
    assert_eq!(
        menu_command(&model, "Добавить изображение"),
        ContextCommand::AddImage
    );
    assert_eq!(
        menu_command(&model, "Вписать весь атлас"),
        ContextCommand::FitAtlas
    );
    assert_eq!(
        menu_command(&model, "Масштаб 100%"),
        ContextCommand::ZoomReset
    );
    assert_eq!(
        menu_item(&model, "Вписать весь атлас").hint.as_deref(),
        Some("F")
    );
    assert!(model.items.iter().all(|item| !item.danger));

    // Canvas menu with a selection keeps it and adds layer/group commands.
    let model = context_menu_for(
        &project,
        &canvas_target,
        &Selection::Location(loc_b.clone()),
    );
    assert_eq!(
        menu_labels(&model),
        vec![
            "Создать заметку здесь",
            "Добавить изображение",
            "Вписать весь атлас",
            "Масштаб 100%",
            "Наверх",
            "Выше",
            "Ниже",
            "Вниз",
        ]
    );
    assert_eq!(menu_sections(&model), vec!["Слой"]);
    assert!(model.items.iter().all(|item| {
        item.label != "Разгруппировать" && item.label != "Сгруппировать"
    }));

    let model = context_menu_for(
        &project,
        &canvas_target,
        &Selection::Path(way_curved.clone()),
    );
    assert_eq!(menu_sections(&model), vec!["Слой"]);
    assert_eq!(
        menu_command(&model, "Вниз"),
        ContextCommand::ZOrder(ZOrderCommand::SendToBack)
    );

    let model = context_menu_for(&project, &canvas_target, &Selection::Anchor(pin_a.clone()));
    assert_eq!(
        menu_labels(&model),
        vec![
            "Создать заметку здесь",
            "Добавить изображение",
            "Вписать весь атлас",
            "Масштаб 100%",
        ]
    );
    assert!(menu_sections(&model).is_empty());

    let model = context_menu_for(&project, &canvas_target, &Selection::Group(grp_1.clone()));
    assert_eq!(menu_sections(&model), vec!["Слой", "Группа"]);
    assert_eq!(
        menu_command(&model, "Разгруппировать"),
        ContextCommand::Ungroup(grp_1.clone())
    );
    assert!(model.items.iter().all(|item| item.label != "Сгруппировать"));
    assert_eq!(
        model.items.last().map(|item| item.label.as_str()),
        Some("Разгруппировать")
    );

    let model = context_menu_for(&project, &canvas_target, &Selection::Note(note_1.clone()));
    assert_eq!(menu_sections(&model), vec!["Слой", "Группа"]);
    assert_eq!(
        menu_command(&model, "Разгруппировать"),
        ContextCommand::Ungroup(grp_1.clone())
    );

    let grouped_set = Selection::Multi(grouped_set);
    let model = context_menu_for(&project, &canvas_target, &grouped_set);
    assert_eq!(menu_sections(&model), vec!["Слой", "Группа"]);
    assert_eq!(
        menu_command(&model, "Разгруппировать"),
        ContextCommand::Ungroup(grp_1.clone())
    );
    assert_eq!(
        menu_command(&model, "Сгруппировать"),
        ContextCommand::GroupSelection
    );
    assert!(menu_item(&model, "Сгруппировать").enabled);
    assert_eq!(
        model.items.last().map(|item| item.label.as_str()),
        Some("Сгруппировать")
    );

    let model = context_menu_for(&project, &canvas_target, &ungrouped);
    assert_eq!(menu_sections(&model), vec!["Слой", "Группа"]);
    assert!(
        model
            .items
            .iter()
            .all(|item| item.label != "Разгруппировать")
    );
    assert!(menu_item(&model, "Сгруппировать").enabled);
    let model = context_menu_for(&full, &canvas_target, &ungrouped);
    assert!(!menu_item(&model, "Сгруппировать").enabled);
    assert!(!menu_item(&model, "Сгруппировать").is_actionable());
}

#[test]
fn context_menu_missing_targets_fall_back_to_the_canvas_menu() {
    let project = demo_project();
    let fallback = ContextTarget::Canvas { world: [0.0, 0.0] };
    for target in [
        ContextTarget::Location(LocationId::from("loc-missing")),
        ContextTarget::Anchor(AnchorId::from("pin-missing")),
        ContextTarget::Path(PathId::from("way-missing")),
        ContextTarget::Note(NoteId::from("note-missing")),
        ContextTarget::Group(GroupId::from("grp-missing")),
    ] {
        let model = context_menu_for(&project, &target, &Selection::None);
        assert_eq!(model.target, fallback, "target {target:?}");
        assert_eq!(
            menu_labels(&model),
            vec![
                "Создать заметку здесь",
                "Добавить изображение",
                "Вписать весь атлас",
                "Масштаб 100%",
            ],
            "target {target:?}"
        );
    }

    // A stale note target still honours the current selection for layer commands.
    let model = context_menu_for(
        &project,
        &ContextTarget::Note(NoteId::from("note-missing")),
        &Selection::Location(LocationId::from("loc-b")),
    );
    assert_eq!(model.target, fallback);
    assert_eq!(menu_sections(&model), vec!["Слой"]);
    assert!(model.items.iter().any(|item| item.label == "Наверх"));
}

#[test]
fn context_menu_names_fall_back_for_blank_titles_and_trim_whitespace() {
    let mut project = demo_project();
    project.title = "   ".to_owned();
    project.locations[0].title = "   ".to_owned();
    project.locations[0].anchors[0].name = String::new();
    project.notes[1].title = "  ".to_owned();
    project.groups[0].name = "   ".to_owned();
    let curved = PathId::from("way-curved");
    let flex = PathId::from("way-flex");
    for path in &mut project.paths {
        if path.id == curved {
            path.name = "  ".to_owned();
            path.duration = "   ".to_owned();
        }
        if path.id == flex {
            path.name = "  Гибкая тропа  ".to_owned();
            path.duration = " 48 ч ".to_owned();
        }
    }

    let model = context_menu_for(
        &project,
        &ContextTarget::Location(LocationId::from("loc-a")),
        &Selection::None,
    );
    assert_eq!(model.name, "Без названия");
    let model = context_menu_for(
        &project,
        &ContextTarget::Anchor(AnchorId::from("pin-a")),
        &Selection::None,
    );
    assert_eq!(model.name, "Точка");
    let model = context_menu_for(
        &project,
        &ContextTarget::Note(NoteId::from("note-2")),
        &Selection::None,
    );
    assert_eq!(model.name, "Без названия");
    let model = context_menu_for(
        &project,
        &ContextTarget::Group(GroupId::from("grp-1")),
        &Selection::None,
    );
    assert_eq!(model.name, "Группа");
    let model = context_menu_for(
        &project,
        &ContextTarget::Canvas { world: [0.0, 0.0] },
        &Selection::None,
    );
    assert_eq!(model.name, "Без названия");
    let model = context_menu_for(
        &project,
        &ContextTarget::Path(curved.clone()),
        &Selection::None,
    );
    assert_eq!(model.name, "Без названия");
    let model = context_menu_for(
        &project,
        &ContextTarget::Path(flex.clone()),
        &Selection::None,
    );
    assert_eq!(model.name, "Гибкая тропа · 48 ч");
}

#[test]
fn context_menu_keyboard_navigation_cycles_and_activates_actionable_items() {
    let project = demo_project();
    let loc_b = LocationId::from("loc-b");
    let model = context_menu_for(
        &project,
        &ContextTarget::Location(loc_b.clone()),
        &Selection::None,
    );
    let expected_indices = vec![0usize, 1, 2, 4, 5, 8, 9, 10, 11, 13];
    assert_eq!(model.actionable_indices(), expected_indices);
    assert_eq!(model.first_actionable(), Some(0));
    assert_eq!(model.last_actionable(), Some(13));
    let mut state = ContextMenuState::open(model.clone(), pos2(100.0, 100.0));
    assert!(state.fresh);
    assert!(state.rect.is_none());
    assert!(state.bounds.is_none());
    assert_eq!(state.highlighted, Some(0));
    assert_eq!(
        state.highlighted_command(),
        Some(&ContextCommand::OpenProperties)
    );
    assert_eq!(state.model(), model);

    // ArrowDown walks every actionable item and wraps around.
    let mut visited = vec![0usize];
    for expected in &expected_indices[1..] {
        assert_eq!(
            menu_key_action(&mut state, Key::ArrowDown),
            MenuKeyAction::MoveHighlight
        );
        assert_eq!(state.highlighted, Some(*expected));
        visited.push(*expected);
    }
    assert_eq!(visited, expected_indices);
    assert_eq!(
        menu_key_action(&mut state, Key::ArrowDown),
        MenuKeyAction::MoveHighlight
    );
    assert_eq!(
        state.highlighted,
        Some(0),
        "ArrowDown wraps to the first item"
    );

    // ArrowUp walks backwards and wraps from the first to the last item.
    assert_eq!(
        menu_key_action(&mut state, Key::ArrowUp),
        MenuKeyAction::MoveHighlight
    );
    assert_eq!(
        state.highlighted,
        Some(13),
        "ArrowUp wraps to the last item"
    );
    for expected in expected_indices.iter().rev().skip(1) {
        assert_eq!(
            menu_key_action(&mut state, Key::ArrowUp),
            MenuKeyAction::MoveHighlight
        );
        assert_eq!(state.highlighted, Some(*expected));
    }
    assert_eq!(state.highlighted, Some(0));

    // Home/End jump to the first/last actionable items; Enter/Space activate.
    assert_eq!(
        menu_key_action(&mut state, Key::End),
        MenuKeyAction::MoveHighlight
    );
    assert_eq!(state.highlighted, Some(13));
    assert_eq!(
        state.highlighted_command(),
        Some(&ContextCommand::DeleteLocation(loc_b.clone()))
    );
    assert_eq!(
        menu_key_action(&mut state, Key::Space),
        MenuKeyAction::Activate(ContextCommand::DeleteLocation(loc_b.clone()))
    );
    assert_eq!(
        state.highlighted,
        Some(13),
        "activation does not move the highlight"
    );
    assert_eq!(
        menu_key_action(&mut state, Key::Home),
        MenuKeyAction::MoveHighlight
    );
    assert_eq!(state.highlighted, Some(0));
    assert_eq!(
        menu_key_action(&mut state, Key::Enter),
        MenuKeyAction::Activate(ContextCommand::OpenProperties)
    );

    // Esc/Tab close without changing the highlight; unrelated keys also close.
    assert_eq!(
        menu_key_action(&mut state, Key::End),
        MenuKeyAction::MoveHighlight
    );
    assert_eq!(
        menu_key_action(&mut state, Key::Escape),
        MenuKeyAction::Close
    );
    assert_eq!(menu_key_action(&mut state, Key::Tab), MenuKeyAction::Close);
    assert_eq!(
        menu_key_action(&mut state, Key::ArrowLeft),
        MenuKeyAction::Close
    );
    assert_eq!(state.highlighted, Some(13));
}

#[test]
fn context_menu_keyboard_skips_disabled_items_and_handles_empty_menus() {
    let project = demo_project();
    let flex = PathId::from("way-flex");
    let model = context_menu_for(
        &project,
        &ContextTarget::Path(flex.clone()),
        &Selection::None,
    );
    let expected = vec![
        0usize, 1, 2, 5, 6, 7, 9, 10, 12, 13, 15, 16, 20, 21, 22, 23, 25,
    ];
    assert_eq!(model.actionable_indices(), expected);
    let disabled = menu_index(&model, "Сбросить изгиб");
    assert_eq!(disabled, 17);
    assert!(!model.items[disabled].enabled);
    assert!(
        model.items[disabled].command.is_some(),
        "disabled item still carries its command"
    );
    assert!(!model.actionable_indices().contains(&disabled));
    let mut state = ContextMenuState::open(model.clone(), pos2(10.0, 10.0));
    assert_eq!(state.highlighted, Some(0));
    for _ in 0..expected.len() {
        assert_eq!(
            menu_key_action(&mut state, Key::ArrowDown),
            MenuKeyAction::MoveHighlight
        );
        assert_ne!(
            state.highlighted,
            Some(disabled),
            "disabled item must never be highlighted"
        );
        assert!(
            state
                .highlighted
                .is_some_and(|index| model.items[index].is_actionable())
        );
    }
    assert_eq!(
        state.highlighted,
        Some(0),
        "full cycle returns to the first actionable item"
    );

    // The disabled reset between "Добавить изгиб" and the layer commands is skipped.
    state.highlighted = Some(16);
    assert_eq!(
        state.highlighted_command(),
        Some(&ContextCommand::AddWaypoint(flex.clone()))
    );
    assert_eq!(
        menu_key_action(&mut state, Key::ArrowDown),
        MenuKeyAction::MoveHighlight
    );
    assert_eq!(state.highlighted, Some(20));
    assert_eq!(
        menu_key_action(&mut state, Key::ArrowUp),
        MenuKeyAction::MoveHighlight
    );
    assert_eq!(state.highlighted, Some(16));

    // Enter/Space on a non-actionable index are ignored.
    state.highlighted = Some(disabled);
    assert!(state.highlighted_command().is_none());
    assert_eq!(
        menu_key_action(&mut state, Key::Enter),
        MenuKeyAction::Ignore
    );
    assert_eq!(
        menu_key_action(&mut state, Key::Space),
        MenuKeyAction::Ignore
    );
    state.highlighted = Some(3);
    assert!(state.highlighted_command().is_none());
    assert_eq!(
        menu_key_action(&mut state, Key::Enter),
        MenuKeyAction::Ignore
    );

    // A menu with no actionable items highlights nothing and ignores Enter/Space.
    let empty_model = ContextMenuModel {
        target: ContextTarget::Canvas { world: [0.0, 0.0] },
        name: "Тест".to_owned(),
        items: vec![
            ContextMenuItem::section("Слой"),
            ContextMenuItem::action("Недоступно", ContextCommand::FitAtlas).enabled(false),
            ContextMenuItem::separator(),
        ],
    };
    assert!(empty_model.actionable_indices().is_empty());
    assert!(empty_model.first_actionable().is_none());
    assert!(empty_model.last_actionable().is_none());
    let mut empty_state = ContextMenuState::open(empty_model, pos2(0.0, 0.0));
    assert!(empty_state.highlighted.is_none());
    assert!(empty_state.highlighted_command().is_none());
    for key in [Key::ArrowDown, Key::ArrowUp, Key::Home, Key::End] {
        assert_eq!(
            menu_key_action(&mut empty_state, key),
            MenuKeyAction::MoveHighlight
        );
        assert!(empty_state.highlighted.is_none());
    }
    assert_eq!(
        menu_key_action(&mut empty_state, Key::Enter),
        MenuKeyAction::Ignore
    );
    assert_eq!(
        menu_key_action(&mut empty_state, Key::Space),
        MenuKeyAction::Ignore
    );
    assert_eq!(
        menu_key_action(&mut empty_state, Key::Escape),
        MenuKeyAction::Close
    );
    assert_eq!(
        menu_key_action(&mut empty_state, Key::Tab),
        MenuKeyAction::Close
    );
}

#[test]
fn context_menu_item_builders_and_actionability() {
    let action = ContextMenuItem::action("Наверх", ContextCommand::FitAtlas);
    assert_eq!(action.kind, ContextMenuItemKind::Action);
    assert!(action.enabled);
    assert!(action.is_actionable());
    assert!(!action.active);
    assert!(!action.danger);
    assert!(action.hint.is_none());
    assert_eq!(action.command, Some(ContextCommand::FitAtlas));

    let disabled = ContextMenuItem::action("Недоступно", ContextCommand::FitAtlas).enabled(false);
    assert!(!disabled.is_actionable());

    let choice = ContextMenuItem::choice(
        "Гибкая",
        ContextCommand::SetPathShape(PathId::from("way-flex"), PathShape::Flex),
        true,
    );
    assert_eq!(choice.kind, ContextMenuItemKind::Choice);
    assert!(choice.active);
    assert!(choice.enabled);
    assert!(choice.is_actionable());
    let disabled_choice =
        ContextMenuItem::choice("Занято", ContextCommand::AddImage, true).enabled(false);
    assert!(disabled_choice.active);
    assert!(!disabled_choice.is_actionable());

    let danger = ContextMenuItem::action(
        "Удалить путь",
        ContextCommand::DeletePath(PathId::from("way-curved")),
    )
    .danger()
    .hint("Del");
    assert!(danger.danger);
    assert_eq!(danger.hint.as_deref(), Some("Del"));
    assert!(danger.is_actionable());

    let section = ContextMenuItem::section("Слой");
    assert_eq!(section.kind, ContextMenuItemKind::Section);
    assert!(section.command.is_none());
    assert!(!section.enabled);
    assert!(!section.is_actionable());

    let separator = ContextMenuItem::separator();
    assert_eq!(separator.kind, ContextMenuItemKind::Separator);
    assert_eq!(separator.label, "");
    assert!(separator.command.is_none());
    assert!(!separator.enabled);
    assert!(!separator.is_actionable());

    let model = ContextMenuModel {
        target: ContextTarget::Canvas { world: [0.0, 0.0] },
        name: "Тест".to_owned(),
        items: vec![
            action,
            disabled,
            choice,
            disabled_choice,
            danger,
            section,
            separator,
        ],
    };
    assert_eq!(model.actionable_indices(), vec![0, 2, 4]);
    assert_eq!(model.first_actionable(), Some(0));
    assert_eq!(model.last_actionable(), Some(4));
    let mut state = ContextMenuState::open(model, pos2(1.0, 2.0));
    assert_eq!(state.highlighted, Some(0));
    state.highlight_last();
    assert_eq!(state.highlighted, Some(4));
    state.highlight_first();
    assert_eq!(state.highlighted, Some(0));
    state.highlight_prev();
    assert_eq!(state.highlighted, Some(4));
    state.highlight_next();
    assert_eq!(state.highlighted, Some(0));
}

#[test]
fn context_menu_geometry_helpers_measure_and_clamp() {
    let items = vec![
        ContextMenuItem::action("А", ContextCommand::FitAtlas),
        ContextMenuItem::choice("Б", ContextCommand::ZoomReset, true),
        ContextMenuItem::section("В"),
        ContextMenuItem::separator(),
    ];
    assert_eq!(
        context_menu_height(&items),
        CONTEXT_MENU_PADDING * 2.0
            + CONTEXT_HEADER_HEIGHT
            + CONTEXT_ITEM_HEIGHT * 2.0
            + CONTEXT_SECTION_HEIGHT
            + CONTEXT_SEPARATOR_HEIGHT
    );
    assert_eq!(context_menu_height(&items), 128.0);

    let project = demo_project();
    let canvas_model = context_menu_for(
        &project,
        &ContextTarget::Canvas { world: [0.0, 0.0] },
        &Selection::None,
    );
    assert_eq!(context_menu_height(&canvas_model.items), 154.0);
    let flex_model = context_menu_for(
        &project,
        &ContextTarget::Path(PathId::from("way-flex")),
        &Selection::None,
    );
    assert_eq!(context_menu_height(&flex_model.items), 666.0);

    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0));
    let size = vec2(CONTEXT_MENU_WIDTH, 300.0);
    // Inside the window the menu opens 2 px below/right of the cursor.
    assert_eq!(
        clamp_menu_pos(pos2(100.0, 100.0), size, bounds),
        pos2(102.0, 102.0)
    );
    assert_eq!(
        clamp_menu_pos(pos2(1192.0, 590.0), size, bounds),
        pos2(1194.0, 592.0)
    );
    // Near the right/bottom edges it is pulled back with an 8 px margin.
    assert_eq!(
        clamp_menu_pos(pos2(1430.0, 890.0), size, bounds),
        pos2(1194.0, 592.0)
    );
    // Near the left/top edges it keeps the 8 px margin.
    assert_eq!(clamp_menu_pos(pos2(0.0, 0.0), size, bounds), pos2(8.0, 8.0));
    assert_eq!(
        clamp_menu_pos(pos2(-50.0, -50.0), size, bounds),
        pos2(8.0, 8.0)
    );
    // Non-finite anchors fall back to the top-left margin.
    assert_eq!(
        clamp_menu_pos(pos2(f32::NAN, f32::INFINITY), size, bounds),
        pos2(8.0, 8.0)
    );
    assert_eq!(
        clamp_menu_pos(pos2(f32::NEG_INFINITY, f32::NAN), size, bounds),
        pos2(8.0, 8.0)
    );

    let shifted = Rect::from_min_size(pos2(100.0, 50.0), vec2(800.0, 600.0));
    assert_eq!(
        clamp_menu_pos(pos2(900.0, 700.0), size, shifted),
        pos2(654.0, 342.0)
    );
    assert_eq!(
        clamp_menu_pos(pos2(0.0, 0.0), size, shifted),
        pos2(108.0, 58.0)
    );

    // A window smaller than the menu still pins the menu to the top-left margin.
    let tiny = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 100.0));
    assert_eq!(
        clamp_menu_pos(pos2(100.0, 50.0), vec2(CONTEXT_MENU_WIDTH, 300.0), tiny),
        pos2(8.0, 8.0)
    );
}

// ----------------------------------------------------------------------
// Task 10: ввод полотна (hit-testing, выбор, drag, панорама, зум, инструменты)
// ----------------------------------------------------------------------

use crate::app::actions::LayerRef;
use crate::app::state::{InlineEdit, InlineTarget, PathTemplate, SelectModifiers, ToastKind, Tool};
use crate::canvas::input::{
    ANCHOR_UV_MARGIN, AnchorGhost, CanvasHover, CanvasInput, CanvasKey, CanvasState, DeleteAction,
    InputOutcome, PointerCapture, cancel_pending_delete, confirm_pending_delete, fit_atlas,
    ghost_at, handle_canvas_input, project_bounds, read_canvas_input, reset_zoom_100, zoom_by,
    zoom_camera_at,
};
use crate::canvas::tool_rail::{
    ADD_IMAGE_LABEL, DOCK_BUTTON, DOCK_GAP, DOCK_ICON_SIZE, DOCK_PADDING, DOCK_SEPARATOR_HEIGHT,
    DOCK_SEPARATOR_WIDTH, DOCK_WIDTH, FIT_BUTTON_PADDING, STATUS_BAR_HEIGHT, STATUS_BUTTON_HEIGHT,
    STATUS_GAP, STATUS_HINT_GAP, STATUS_ICON_SIZE, STATUS_PADDING, STATUS_PROGRESS_GAP,
    TOOL_BUTTONS, ZOOM_BUTTON, ZOOM_LABEL_WIDTH, hint_text, show_status_bar, show_tool_dock,
};
use crate::geometry::{
    DEFAULT_BEND, MAX_ZOOM, MIN_ZOOM, layout_path_labels, path_geometry,
    resolved_waypoint_positions, wheel_zoom_factor,
};
use egui::{Event, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, TouchPhase};

fn input_viewport() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0))
}

fn input_tab() -> AtlasTab {
    menu_tab(demo_project())
}

fn screen_at(tab: &AtlasTab, world: [f32; 2]) -> Pos2 {
    let viewport = input_viewport();
    let screen = tab.camera.world_to_screen(world);
    pos2(viewport.min.x + screen[0], viewport.min.y + screen[1])
}

fn hover_world(tab: &mut AtlasTab, state: &mut CanvasState, world: [f32; 2]) -> InputOutcome {
    let pointer = screen_at(tab, world);
    let input = CanvasInput::hover(pointer);
    handle_canvas_input(tab, state, input_viewport(), &input)
}

fn click_world(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    world: [f32; 2],
    modifiers: SelectModifiers,
) -> InputOutcome {
    let pointer = screen_at(tab, world);
    let input = CanvasInput::click(pointer, modifiers);
    handle_canvas_input(tab, state, input_viewport(), &input)
}

fn press_world(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    world: [f32; 2],
    modifiers: SelectModifiers,
) -> InputOutcome {
    let pointer = screen_at(tab, world);
    let input = CanvasInput::press(pointer, modifiers);
    handle_canvas_input(tab, state, input_viewport(), &input)
}

fn drag_world(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    world: [f32; 2],
    modifiers: SelectModifiers,
) -> InputOutcome {
    let pointer = screen_at(tab, world);
    let input = CanvasInput::drag(pointer, modifiers);
    handle_canvas_input(tab, state, input_viewport(), &input)
}

fn release_world(
    tab: &mut AtlasTab,
    state: &mut CanvasState,
    world: [f32; 2],
    modifiers: SelectModifiers,
) -> InputOutcome {
    let pointer = screen_at(tab, world);
    let input = CanvasInput::release(pointer, modifiers);
    handle_canvas_input(tab, state, input_viewport(), &input)
}

fn key_input(tab: &mut AtlasTab, state: &mut CanvasState, key: Key) -> InputOutcome {
    handle_canvas_input(tab, state, input_viewport(), &CanvasInput::key(key))
}

fn key_with_input(tab: &mut AtlasTab, state: &mut CanvasState, key: CanvasKey) -> InputOutcome {
    handle_canvas_input(tab, state, input_viewport(), &CanvasInput::key_with(key))
}

fn path_midpoint(project: &Project, id: &PathId) -> [f32; 2] {
    let path = project
        .paths
        .iter()
        .find(|path| &path.id == id)
        .expect("path must exist");
    path_geometry(project, path)
        .expect("path geometry must exist")
        .point_at(0.5)
}

#[test]
fn input_hover_prioritises_handle_waypoint_anchor_label_and_z_order_blocks() {
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let loc_a = LocationId::from("loc-a");
    let loc_b = LocationId::from("loc-b");
    let note_1 = NoteId::from("note-1");
    let note_2 = NoteId::from("note-2");
    let pin_a = AnchorId::from("pin-a");
    let pin_b = AnchorId::from("pin-b");
    let pin_c = AnchorId::from("pin-c");
    let pin_d = AnchorId::from("pin-d");
    let way_curved = PathId::from("way-curved");
    let way_flex = PathId::from("way-flex");
    let way_around = PathId::from("way-around");

    // Empty canvas clears the hover.
    hover_world(&mut tab, &mut state, [1300.0, 700.0]);
    assert_eq!(state.hover, CanvasHover::default());

    // Blocks: plaque area of loc-a, free note-2, and z-order tie-break note over location.
    hover_world(&mut tab, &mut state, [20.0, 250.0]);
    assert_eq!(state.hover.location, Some(loc_a.clone()));
    assert_eq!(state.hover.note, None);
    hover_world(&mut tab, &mut state, [470.0, 380.0]);
    assert_eq!(state.hover.note, Some(note_2.clone()));
    assert_eq!(state.hover.location, None);
    hover_world(&mut tab, &mut state, [150.0, 100.0]);
    assert_eq!(state.hover.note, Some(note_1.clone()));
    assert_eq!(state.hover.location, None);
    tab.project.locations[0].z_index = 10;
    hover_world(&mut tab, &mut state, [150.0, 100.0]);
    assert_eq!(state.hover.location, Some(loc_a.clone()));
    assert_eq!(state.hover.note, None);
    tab.project.locations[0].z_index = 0;

    // Anchors win over the blocks and paths underneath them.
    hover_world(&mut tab, &mut state, [60.0, 40.0]);
    assert_eq!(state.hover.anchor, Some(pin_a.clone()));
    assert_eq!(state.hover.note, None);
    assert_eq!(state.hover.location, None);
    hover_world(&mut tab, &mut state, [850.0, 140.0]);
    assert_eq!(state.hover.anchor, Some(pin_c.clone()));
    assert_eq!(state.hover.path, None);

    // Resize handle of the selected location wins over everything underneath.
    tab.selection = Selection::Location(loc_a.clone());
    hover_world(&mut tab, &mut state, [300.0, 200.0]);
    assert_eq!(state.hover.resize_handle, Some(loc_a.clone()));
    assert_eq!(state.hover.location, None);
    assert_eq!(state.hover.path, None);

    // Waypoint markers are active only for the selected Flex/Angular Over path.
    tab.selection = Selection::Path(way_flex.clone());
    let a = anchor_world_pos_by_id(&tab.project, &pin_b).expect("pin-b");
    let b = anchor_world_pos_by_id(&tab.project, &pin_d).expect("pin-d");
    let waypoints = resolved_waypoint_positions(a, b, PathShape::Flex, &[]);
    assert_eq!(waypoints.len(), 2);
    hover_world(&mut tab, &mut state, waypoints[0]);
    assert_eq!(state.hover.waypoint, Some((way_flex.clone(), 0)));
    assert_eq!(state.hover.anchor, None);
    hover_world(&mut tab, &mut state, waypoints[1]);
    assert_eq!(state.hover.waypoint, Some((way_flex.clone(), 1)));
    hover_world(&mut tab, &mut state, [270.0, 100.0]);
    assert_eq!(state.hover.anchor, Some(pin_b.clone()));
    assert_eq!(state.hover.waypoint, None);

    // Curved paths do not expose waypoint markers even when selected.
    tab.selection = Selection::Path(way_curved.clone());
    hover_world(&mut tab, &mut state, waypoints[0]);
    assert_eq!(state.hover.waypoint, None);
    let curved_mid = path_midpoint(&tab.project, &way_curved);
    hover_world(&mut tab, &mut state, curved_mid);
    assert_eq!(state.hover.path, Some(way_curved.clone()));
    assert_eq!(state.hover.waypoint, None);

    // Path line and measured label hits report the owning path.
    tab.selection = Selection::None;
    let around_mid = path_midpoint(&tab.project, &way_around);
    hover_world(&mut tab, &mut state, around_mid);
    assert_eq!(state.hover.path, Some(way_around.clone()));
    assert_eq!(state.hover.location, None);
    let labels = layout_path_labels(&tab.project);
    let label = labels
        .iter()
        .find(|label| label.path_id == way_around)
        .expect("label for way-around");
    hover_world(&mut tab, &mut state, label.rect.center());
    assert_eq!(state.hover.path, Some(way_around.clone()));

    // Non-select tools report only their own hover state.
    tab.tool = Tool::Hand;
    hover_world(&mut tab, &mut state, [60.0, 40.0]);
    assert_eq!(state.hover, CanvasHover::default());
    tab.tool = Tool::Road;
    hover_world(&mut tab, &mut state, [60.0, 40.0]);
    assert_eq!(state.hover.anchor, Some(pin_a.clone()));
    assert_eq!(state.hover.location, None);

    // Point tool: ghost snaps to the image and is blocked by notes, plaques and anchors.
    tab.tool = Tool::Point;
    hover_world(&mut tab, &mut state, [150.0, 180.0]);
    let ghost = state.ghost.clone().expect("ghost inside the image");
    assert_eq!(ghost.location_id, loc_a);
    assert_close(ghost.u, 0.5, 1e-5);
    assert_close(ghost.v, 0.9, 1e-5);
    assert_close(ghost.world[0], 150.0, 1e-4);
    assert_close(ghost.world[1], 180.0, 1e-4);
    hover_world(&mut tab, &mut state, [150.0, 100.0]);
    assert_eq!(state.ghost, None, "a note over the image blocks the ghost");
    hover_world(&mut tab, &mut state, [20.0, 250.0]);
    assert_eq!(state.ghost, None, "the plaque is not an image point");
    hover_world(&mut tab, &mut state, [1.0, 1.0]);
    let ghost = state.ghost.clone().expect("ghost near the corner");
    assert_close(ghost.u, ANCHOR_UV_MARGIN, 1e-5);
    assert_close(ghost.v, ANCHOR_UV_MARGIN, 1e-5);
    assert_close(ghost.world[0], 7.5, 1e-4);
    assert_close(ghost.world[1], 5.0, 1e-4);

    // Pure ghost_at agrees with the hover state and ignores labels passed as empty.
    let project = tab.project.clone();
    assert!(ghost_at(&project, [150.0, 180.0], &[]).is_some());
    assert!(ghost_at(&project, [150.0, 100.0], &[]).is_none());
    assert!(ghost_at(&project, [20.0, 250.0], &[]).is_none());
    assert!(ghost_at(&project, [1300.0, 700.0], &[]).is_none());
    assert!(ghost_at(&project, [990.0, 220.0], &[]).is_some_and(|g| g.location_id == loc_b));
}

#[test]
fn input_select_click_respects_groups_alt_and_additive_blocks() {
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let loc_a = LocationId::from("loc-a");
    let loc_b = LocationId::from("loc-b");
    let note_2 = NoteId::from("note-2");
    let pin_a = AnchorId::from("pin-a");
    let grp_1 = GroupId::from("grp-1");
    let way_around = PathId::from("way-around");

    // Plain click selects a standalone location and completes a no-op drag.
    let outcome = click_world(&mut tab, &mut state, [990.0, 320.0], SelectModifiers::NONE);
    assert!(outcome.repaint);
    assert_eq!(tab.selection, Selection::Location(loc_b.clone()));
    assert!(tab.drag.is_none());
    assert!(state.capture.is_none());
    assert_eq!(tab.history.undo_len(), 0);

    // A group member selects the whole group; Alt selects the individual block.
    click_world(&mut tab, &mut state, [20.0, 250.0], SelectModifiers::NONE);
    assert_eq!(tab.selection, Selection::Group(grp_1.clone()));
    click_world(&mut tab, &mut state, [20.0, 250.0], SelectModifiers::NONE);
    assert_eq!(
        tab.selection,
        Selection::Group(grp_1.clone()),
        "clicking a member of the selected group keeps the group"
    );
    click_world(&mut tab, &mut state, [20.0, 250.0], SelectModifiers::ALT);
    assert_eq!(tab.selection, Selection::Location(loc_a.clone()));

    // Shift/Ctrl clicks build and shrink a multi selection of blocks only.
    click_world(&mut tab, &mut state, [990.0, 320.0], SelectModifiers::NONE);
    click_world(&mut tab, &mut state, [20.0, 250.0], SelectModifiers::SHIFT);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_a.clone()),
            BlockRef::Location(loc_b.clone()),
        ]))
    );
    click_world(&mut tab, &mut state, [20.0, 250.0], SelectModifiers::SHIFT);
    assert_eq!(tab.selection, Selection::Location(loc_b.clone()));
    click_world(&mut tab, &mut state, [470.0, 380.0], SelectModifiers::CTRL);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_b.clone()),
            BlockRef::Note(note_2.clone()),
        ]))
    );
    click_world(&mut tab, &mut state, [990.0, 320.0], SelectModifiers::SHIFT);
    assert_eq!(tab.selection, Selection::Note(note_2.clone()));

    // Clicking a member of the selected multi keeps it and starts a group drag.
    click_world(&mut tab, &mut state, [990.0, 320.0], SelectModifiers::SHIFT);
    let multi = Selection::Multi(HashSet::from([
        BlockRef::Location(loc_b.clone()),
        BlockRef::Note(note_2.clone()),
    ]));
    assert_eq!(tab.selection, multi);
    click_world(&mut tab, &mut state, [990.0, 320.0], SelectModifiers::NONE);
    assert_eq!(tab.selection, multi);
    assert!(tab.drag.is_none());

    // Paths and anchors are always selected alone, even with Shift.
    let around_mid = path_midpoint(&tab.project, &way_around);
    click_world(&mut tab, &mut state, around_mid, SelectModifiers::SHIFT);
    assert_eq!(tab.selection, Selection::Path(way_around));
    click_world(&mut tab, &mut state, [60.0, 40.0], SelectModifiers::SHIFT);
    assert_eq!(tab.selection, Selection::Anchor(pin_a.clone()));

    // Clicking empty canvas clears the selection.
    let outcome = click_world(&mut tab, &mut state, [1300.0, 700.0], SelectModifiers::NONE);
    assert!(outcome.repaint);
    assert_eq!(tab.selection, Selection::None);
    assert!(state.capture.is_none());
    assert_eq!(
        tab.history.undo_len(),
        0,
        "selection changes are not history"
    );
}

#[test]
fn input_drag_moves_locations_notes_resize_and_waypoints_through_actions() {
    let loc_a = LocationId::from("loc-a");
    let loc_b = LocationId::from("loc-b");
    let note_1 = NoteId::from("note-1");
    let note_2 = NoteId::from("note-2");
    let pin_b = AnchorId::from("pin-b");
    let pin_d = AnchorId::from("pin-d");
    let way_flex = PathId::from("way-flex");

    // Location drag: cumulative delta, one history entry, undo restores.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let outcome = press_world(&mut tab, &mut state, [990.0, 320.0], SelectModifiers::NONE);
    assert!(outcome.repaint);
    assert_eq!(tab.selection, Selection::Location(loc_b.clone()));
    let session = tab.drag.clone().expect("move drag must start");
    assert_eq!(session.dx, 0.0);
    assert_eq!(session.dy, 0.0);
    assert!(!session.moved);
    assert!(matches!(
        state.capture,
        Some(PointerCapture::Drag { started: false, .. })
    ));
    assert!(tab.history.in_transaction());

    drag_world(&mut tab, &mut state, [1040.0, 350.0], SelectModifiers::NONE);
    let loc = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == loc_b)
        .expect("loc-b");
    assert_eq!((loc.x, loc.y), (750.0, 70.0));
    let session = tab.drag.clone().expect("move drag active");
    assert_eq!((session.dx, session.dy), (50.0, 30.0));
    assert!(session.moved);
    assert!(matches!(
        state.capture,
        Some(PointerCapture::Drag { started: true, .. })
    ));

    drag_world(&mut tab, &mut state, [1020.0, 340.0], SelectModifiers::NONE);
    let loc = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == loc_b)
        .expect("loc-b");
    assert_eq!((loc.x, loc.y), (730.0, 60.0), "drag uses the total delta");
    assert_eq!(tab.history.undo_len(), 0);
    let outcome = release_world(&mut tab, &mut state, [1020.0, 340.0], SelectModifiers::NONE);
    assert!(outcome.repaint);
    assert!(tab.drag.is_none());
    assert!(state.capture.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    let loc = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == loc_b)
        .expect("loc-b");
    assert_eq!((loc.x, loc.y), (700.0, 40.0));

    // Movement below the 3 px threshold does not move the object or record history.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    press_world(&mut tab, &mut state, [990.0, 320.0], SelectModifiers::NONE);
    drag_world(&mut tab, &mut state, [991.0, 321.0], SelectModifiers::NONE);
    let session = tab.drag.clone().expect("drag session");
    assert!(!session.moved);
    assert_eq!((session.dx, session.dy), (0.0, 0.0));
    release_world(&mut tab, &mut state, [991.0, 321.0], SelectModifiers::NONE);
    assert!(tab.drag.is_none());
    assert_eq!(tab.history.undo_len(), 0);
    let loc = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == loc_b)
        .expect("loc-b");
    assert_eq!((loc.x, loc.y), (700.0, 40.0));

    // Free note drag.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    press_world(&mut tab, &mut state, [470.0, 380.0], SelectModifiers::NONE);
    assert_eq!(tab.selection, Selection::Note(note_2.clone()));
    drag_world(&mut tab, &mut state, [500.0, 410.0], SelectModifiers::NONE);
    let note = tab
        .project
        .notes
        .iter()
        .find(|note| note.id == note_2)
        .expect("note-2");
    assert_eq!((note.x, note.y), (450.0, 360.0));
    release_world(&mut tab, &mut state, [500.0, 410.0], SelectModifiers::NONE);
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    let note = tab
        .project
        .notes
        .iter()
        .find(|note| note.id == note_2)
        .expect("note-2");
    assert_eq!((note.x, note.y), (420.0, 330.0));

    // Alt+drag of an attached note moves it alone and updates (u, v).
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    press_world(&mut tab, &mut state, [100.0, 110.0], SelectModifiers::ALT);
    assert_eq!(tab.selection, Selection::Note(note_1.clone()));
    drag_world(&mut tab, &mut state, [130.0, 130.0], SelectModifiers::ALT);
    let note = tab
        .project
        .notes
        .iter()
        .find(|note| note.id == note_1)
        .expect("note-1");
    assert_close(note.x, 60.0, 1e-3);
    assert_close(note.y, 40.0, 1e-3);
    let attachment = note.attachment.clone().expect("note stays attached");
    let NoteAttachment::Location { location_id, u, v } = attachment else {
        panic!("expected Location attachment");
    };
    assert_eq!(location_id, loc_a);
    assert_close(u, 0.2, 1e-3);
    assert_close(v, 0.2, 1e-3);
    release_world(&mut tab, &mut state, [130.0, 130.0], SelectModifiers::ALT);
    assert_eq!(tab.history.undo_len(), 1);

    // Plain drag of a group member moves the whole group; the attached note follows
    // its location once and keeps its relative (u, v).
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    press_world(&mut tab, &mut state, [100.0, 110.0], SelectModifiers::NONE);
    assert_eq!(tab.selection, Selection::Group(GroupId::from("grp-1")));
    drag_world(&mut tab, &mut state, [130.0, 130.0], SelectModifiers::NONE);
    let location = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == loc_a)
        .expect("loc-a");
    assert_close(location.x, 30.0, 1e-3);
    assert_close(location.y, 20.0, 1e-3);
    let note = tab
        .project
        .notes
        .iter()
        .find(|note| note.id == note_1)
        .expect("note-1");
    assert_close(note.x, 60.0, 1e-3);
    assert_close(note.y, 40.0, 1e-3);
    let attachment = note.attachment.clone().expect("note stays attached");
    let NoteAttachment::Location { u, v, .. } = attachment else {
        panic!("expected Location attachment");
    };
    assert_close(u, 0.1, 1e-3);
    assert_close(v, 0.1, 1e-3);
    let other = tab
        .project
        .notes
        .iter()
        .find(|note| note.id == note_2)
        .expect("note-2");
    assert_eq!((other.x, other.y), (420.0, 330.0));
    release_world(&mut tab, &mut state, [130.0, 130.0], SelectModifiers::NONE);
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    let location = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == loc_a)
        .expect("loc-a");
    assert_eq!((location.x, location.y), (0.0, 0.0));
    let note = tab
        .project
        .notes
        .iter()
        .find(|note| note.id == note_1)
        .expect("note-1");
    assert_close(note.x, 30.0, 1e-3);
    assert_close(note.y, 20.0, 1e-3);

    // Resize through the selected location's handle; attached notes follow the width.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.selection = Selection::Location(loc_a.clone());
    press_world(&mut tab, &mut state, [300.0, 200.0], SelectModifiers::NONE);
    let session = tab.drag.clone().expect("resize drag must start");
    assert!(matches!(
        session.kind,
        crate::app::state::DragKind::Resize(_)
    ));
    drag_world(&mut tab, &mut state, [400.0, 200.0], SelectModifiers::NONE);
    let location = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == loc_a)
        .expect("loc-a");
    assert_eq!(location.width, 400.0);
    let note = tab
        .project
        .notes
        .iter()
        .find(|note| note.id == note_1)
        .expect("note-1");
    assert_close(note.x, 40.0, 1e-3);
    assert_close(note.y, 400.0 / 1.5 * 0.1, 1e-3);
    drag_world(&mut tab, &mut state, [360.0, 200.0], SelectModifiers::NONE);
    let location = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == loc_a)
        .expect("loc-a");
    assert_eq!(location.width, 360.0, "resize uses the total delta");
    release_world(&mut tab, &mut state, [360.0, 200.0], SelectModifiers::NONE);
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    let location = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == loc_a)
        .expect("loc-a");
    assert_eq!(location.width, 300.0);
    let note = tab
        .project
        .notes
        .iter()
        .find(|note| note.id == note_1)
        .expect("note-1");
    assert_close(note.x, 30.0, 1e-3);
    assert_close(note.y, 20.0, 1e-3);

    // Waypoint drag materialises default waypoints and converts the world delta to along/across.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.selection = Selection::Path(way_flex.clone());
    let a = anchor_world_pos_by_id(&tab.project, &pin_b).expect("pin-b");
    let b = anchor_world_pos_by_id(&tab.project, &pin_d).expect("pin-d");
    let defaults = resolved_waypoint_positions(a, b, PathShape::Flex, &[]);
    let origin = defaults[0];
    press_world(&mut tab, &mut state, origin, SelectModifiers::NONE);
    let session = tab.drag.clone().expect("waypoint drag must start");
    assert!(matches!(
        session.kind,
        crate::app::state::DragKind::Waypoint { .. }
    ));
    drag_world(
        &mut tab,
        &mut state,
        [origin[0] + 20.0, origin[1] + 10.0],
        SelectModifiers::NONE,
    );
    let path = tab
        .project
        .paths
        .iter()
        .find(|path| path.id == way_flex)
        .expect("way-flex");
    assert_eq!(path.waypoints.len(), defaults.len());
    let expected = PathWaypoint::from_world(a, b, [origin[0] + 20.0, origin[1] + 10.0]);
    assert_close(path.waypoints[0].along, expected.along, 1e-4);
    assert_close(path.waypoints[0].across, expected.across, 1e-4);
    let second = PathWaypoint::from_world(a, b, defaults[1]);
    assert_close(path.waypoints[1].along, second.along, 1e-4);
    assert_close(path.waypoints[1].across, second.across, 1e-4);
    drag_world(
        &mut tab,
        &mut state,
        [origin[0] + 30.0, origin[1] + 15.0],
        SelectModifiers::NONE,
    );
    let path = tab
        .project
        .paths
        .iter()
        .find(|path| path.id == way_flex)
        .expect("way-flex");
    let expected = PathWaypoint::from_world(a, b, [origin[0] + 30.0, origin[1] + 15.0]);
    assert_close(path.waypoints[0].along, expected.along, 1e-4);
    assert_close(path.waypoints[0].across, expected.across, 1e-4);
    release_world(
        &mut tab,
        &mut state,
        [origin[0] + 30.0, origin[1] + 15.0],
        SelectModifiers::NONE,
    );
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    let path = tab
        .project
        .paths
        .iter()
        .find(|path| path.id == way_flex)
        .expect("way-flex");
    assert!(
        path.waypoints.is_empty(),
        "undo restores unmaterialised waypoints"
    );
}

#[test]
fn input_pan_hand_middle_space_and_wheel_zoom() {
    // Dragging empty canvas with Select clears the selection and pans the camera.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.selection = Selection::Location(LocationId::from("loc-b"));
    let viewport = input_viewport();
    let press = CanvasInput::press(pos2(1100.0, 600.0), SelectModifiers::NONE);
    let outcome = handle_canvas_input(&mut tab, &mut state, viewport, &press);
    assert!(outcome.repaint);
    assert_eq!(tab.selection, Selection::None);
    assert_eq!(
        state.capture,
        Some(PointerCapture::Pan {
            last_screen: pos2(1100.0, 600.0),
            primary: true,
        })
    );
    handle_canvas_input(
        &mut tab,
        &mut state,
        viewport,
        &CanvasInput::drag(pos2(1140.0, 630.0), SelectModifiers::NONE),
    );
    assert_eq!(tab.camera, Camera::new(40.0, 30.0, 1.0));
    assert_eq!(
        state.capture,
        Some(PointerCapture::Pan {
            last_screen: pos2(1140.0, 630.0),
            primary: true,
        })
    );
    handle_canvas_input(
        &mut tab,
        &mut state,
        viewport,
        &CanvasInput::release(pos2(1140.0, 630.0), SelectModifiers::NONE),
    );
    assert_eq!(tab.camera, Camera::new(40.0, 30.0, 1.0));
    assert!(state.capture.is_none());

    // Hand tool pans even when pressing on top of a block; nothing gets selected.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let outcome = key_input(&mut tab, &mut state, Key::H);
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Hand);
    handle_canvas_input(
        &mut tab,
        &mut state,
        viewport,
        &CanvasInput::press(pos2(20.0, 250.0), SelectModifiers::NONE),
    );
    assert_eq!(tab.selection, Selection::None);
    assert!(matches!(
        state.capture,
        Some(PointerCapture::Pan { primary: true, .. })
    ));
    handle_canvas_input(
        &mut tab,
        &mut state,
        viewport,
        &CanvasInput::drag(pos2(-10.0, 265.0), SelectModifiers::NONE),
    );
    assert_eq!(tab.camera, Camera::new(-30.0, 15.0, 1.0));
    handle_canvas_input(
        &mut tab,
        &mut state,
        viewport,
        &CanvasInput::release(pos2(-10.0, 265.0), SelectModifiers::NONE),
    );
    assert!(state.capture.is_none());
    assert_eq!(tab.tool, Tool::Hand);

    // Space+drag pans in Select without selecting the location under the pointer.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let space_press = CanvasInput {
        pointer: Some(pos2(990.0, 320.0)),
        primary_pressed: true,
        primary_down: true,
        space_down: true,
        ..CanvasInput::default()
    };
    handle_canvas_input(&mut tab, &mut state, viewport, &space_press);
    assert!(state.space_down);
    assert_eq!(tab.selection, Selection::None);
    assert_eq!(
        state.capture,
        Some(PointerCapture::Pan {
            last_screen: pos2(990.0, 320.0),
            primary: true,
        })
    );
    let space_drag = CanvasInput {
        pointer: Some(pos2(1010.0, 340.0)),
        primary_down: true,
        space_down: true,
        ..CanvasInput::default()
    };
    handle_canvas_input(&mut tab, &mut state, viewport, &space_drag);
    assert_eq!(tab.camera, Camera::new(20.0, 20.0, 1.0));
    handle_canvas_input(
        &mut tab,
        &mut state,
        viewport,
        &CanvasInput::release(pos2(1010.0, 340.0), SelectModifiers::NONE),
    );
    assert!(state.capture.is_none());
    assert_eq!(tab.selection, Selection::None);

    // Middle-button drag pans in any tool without touching the selection or blocks.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let middle_press = CanvasInput {
        pointer: Some(pos2(990.0, 320.0)),
        middle_pressed: true,
        middle_down: true,
        ..CanvasInput::default()
    };
    handle_canvas_input(&mut tab, &mut state, viewport, &middle_press);
    assert_eq!(
        state.capture,
        Some(PointerCapture::Pan {
            last_screen: pos2(990.0, 320.0),
            primary: false,
        })
    );
    assert_eq!(tab.selection, Selection::None);
    assert!(tab.drag.is_none());
    let middle_drag = CanvasInput {
        pointer: Some(pos2(1015.0, 300.0)),
        middle_down: true,
        ..CanvasInput::default()
    };
    handle_canvas_input(&mut tab, &mut state, viewport, &middle_drag);
    assert_eq!(tab.camera, Camera::new(25.0, -20.0, 1.0));
    let middle_release = CanvasInput {
        pointer: Some(pos2(1015.0, 300.0)),
        middle_released: true,
        ..CanvasInput::default()
    };
    handle_canvas_input(&mut tab, &mut state, viewport, &middle_release);
    assert!(state.capture.is_none());
    let loc_b = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == LocationId::from("loc-b"))
        .expect("loc-b");
    assert_eq!((loc_b.x, loc_b.y), (700.0, 40.0));

    // Wheel zoom keeps the world point under the cursor fixed.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let cursor = pos2(400.0, 300.0);
    let world_before = tab.camera.screen_to_world([cursor.x, cursor.y]);
    let outcome = handle_canvas_input(
        &mut tab,
        &mut state,
        viewport,
        &CanvasInput::wheel(cursor, 120.0),
    );
    assert!(outcome.repaint);
    let expected_zoom = wheel_zoom_factor(120.0);
    assert_close(tab.camera.zoom, expected_zoom, 1e-5);
    assert!(tab.camera.zoom > 1.0);
    let world_after = tab.camera.screen_to_world([cursor.x, cursor.y]);
    assert_close(world_after[0], world_before[0], 1e-3);
    assert_close(world_after[1], world_before[1], 1e-3);
    let zoomed_in = tab.camera.zoom;
    let outcome = handle_canvas_input(
        &mut tab,
        &mut state,
        viewport,
        &CanvasInput::wheel(cursor, -240.0),
    );
    assert!(outcome.repaint);
    assert!(tab.camera.zoom < zoomed_in);
    let world_after = tab.camera.screen_to_world([cursor.x, cursor.y]);
    assert_close(world_after[0], world_before[0], 1e-3);
    assert_close(world_after[1], world_before[1], 1e-3);

    // Wheel outside the canvas, zero delta and wheel during capture are ignored.
    let camera = tab.camera;
    let outcome = handle_canvas_input(
        &mut tab,
        &mut state,
        viewport,
        &CanvasInput::wheel(pos2(1500.0, 100.0), -120.0),
    );
    assert!(!outcome.repaint);
    assert_eq!(tab.camera, camera);
    let outcome = handle_canvas_input(
        &mut tab,
        &mut state,
        viewport,
        &CanvasInput::wheel(cursor, 0.0),
    );
    assert!(!outcome.repaint);
    assert_eq!(tab.camera, camera);

    let mut tab = input_tab();
    let mut state = CanvasState::new();
    handle_canvas_input(
        &mut tab,
        &mut state,
        viewport,
        &CanvasInput::press(pos2(1100.0, 600.0), SelectModifiers::NONE),
    );
    let pan_with_wheel = CanvasInput {
        pointer: Some(pos2(1110.0, 600.0)),
        primary_down: true,
        scroll_delta_y: -120.0,
        ..CanvasInput::default()
    };
    handle_canvas_input(&mut tab, &mut state, viewport, &pan_with_wheel);
    assert_eq!(tab.camera, Camera::new(10.0, 0.0, 1.0));
    assert!(state.capture.is_some());

    // Zoom helpers: button steps, 100% reset and fit.
    let mut tab = input_tab();
    assert!(zoom_by(&mut tab, viewport, 1.15));
    assert_close(tab.camera.zoom, 1.15, 1e-5);
    let world_center = tab.camera.screen_to_world([720.0, 450.0]);
    assert_close(world_center[0], 720.0, 1e-2);
    assert_close(world_center[1], 450.0, 1e-2);
    assert!(reset_zoom_100(&mut tab, viewport));
    assert_close(tab.camera.zoom, 1.0, 1e-5);
    assert!(!reset_zoom_100(&mut tab, viewport));
    assert!(!zoom_camera_at(&mut tab, viewport, pos2(100.0, 100.0), 0.0));
    assert!(!zoom_camera_at(
        &mut tab,
        viewport,
        pos2(100.0, 100.0),
        -1.0
    ));
    assert!(!zoom_camera_at(
        &mut tab,
        viewport,
        pos2(100.0, 100.0),
        f32::NAN
    ));
    assert_close(tab.camera.zoom, 1.0, 1e-5);

    let mut tab = input_tab();
    tab.camera = Camera::new(50.0, 60.0, 0.8);
    let bounds = project_bounds(&tab.project).expect("demo bounds");
    let mut expected = Camera::default();
    expected.fit_view(bounds, [1440.0, 900.0]);
    assert!(fit_atlas(&mut tab, viewport));
    assert_eq!(tab.camera, expected);
    assert!(!fit_atlas(&mut tab, viewport));
    assert!(!fit_atlas(&mut tab, Rect::ZERO));

    let mut empty = menu_tab(Project::default());
    assert!(project_bounds(&empty.project).is_none());
    assert!(fit_atlas(&mut empty, viewport));
    assert_eq!(empty.camera, Camera::new(720.0, 450.0, 1.0));
}

#[test]
fn input_tools_hotkeys_switch_and_ignore_captured_keyboard() {
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    state.draft = Some(DraftPath::to_cursor(
        AnchorId::from("pin-a"),
        [500.0, 300.0],
    ));
    state.ghost = Some(AnchorGhost {
        location_id: LocationId::from("loc-a"),
        u: 0.5,
        v: 0.5,
        world: [150.0, 100.0],
    });
    state.marquee = Some(WorldRect::new(0.0, 0.0, 10.0, 10.0));

    let outcome = key_input(&mut tab, &mut state, Key::H);
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Hand);
    assert!(state.draft.is_none());
    assert!(state.ghost.is_none());
    assert!(state.marquee.is_none());
    assert_eq!(state.hover, CanvasHover::default());

    for (key, tool) in [
        (Key::P, Tool::Point),
        (Key::R, Tool::Road),
        (Key::T, Tool::Note),
        (Key::V, Tool::Select),
    ] {
        let outcome = key_input(&mut tab, &mut state, key);
        assert!(outcome.repaint, "{key:?}");
        assert_eq!(tab.tool, tool, "{key:?}");
    }
    let outcome = key_input(&mut tab, &mut state, Key::V);
    assert!(!outcome.repaint, "selecting the active tool is a no-op");
    assert_eq!(tab.tool, Tool::Select);

    // Ctrl/Alt-modified tool letters are not tool shortcuts.
    let outcome = key_with_input(&mut tab, &mut state, CanvasKey::ctrl(Key::P));
    assert!(!outcome.repaint);
    assert_eq!(tab.tool, Tool::Select);
    let outcome = key_with_input(&mut tab, &mut state, CanvasKey::alt(Key::R));
    assert!(!outcome.repaint);
    assert_eq!(tab.tool, Tool::Select);

    // Captured keyboard (text input focus) suppresses tools, deletion and file shortcuts.
    tab.selection = Selection::Location(LocationId::from("loc-b"));
    let captured = CanvasInput {
        keys: vec![
            CanvasKey::plain(Key::R),
            CanvasKey::plain(Key::Delete),
            CanvasKey::ctrl(Key::S),
            CanvasKey::ctrl(Key::O),
            CanvasKey::ctrl(Key::Z),
        ],
        keyboard_captured: true,
        ..CanvasInput::default()
    };
    let outcome = handle_canvas_input(&mut tab, &mut state, input_viewport(), &captured);
    assert_eq!(outcome, InputOutcome::default());
    assert_eq!(tab.tool, Tool::Select);
    assert_eq!(
        tab.selection,
        Selection::Location(LocationId::from("loc-b"))
    );
    assert!(state.pending_delete.is_none());
    assert_eq!(tab.history.undo_len(), 0);

    // While a pointer capture is active, hotkeys are ignored.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let viewport = input_viewport();
    handle_canvas_input(
        &mut tab,
        &mut state,
        viewport,
        &CanvasInput::press(pos2(1100.0, 600.0), SelectModifiers::NONE),
    );
    let captured_drag = CanvasInput {
        pointer: Some(pos2(1110.0, 600.0)),
        primary_down: true,
        keys: vec![CanvasKey::plain(Key::H), CanvasKey::ctrl(Key::S)],
        ..CanvasInput::default()
    };
    let outcome = handle_canvas_input(&mut tab, &mut state, viewport, &captured_drag);
    assert!(!outcome.save_requested);
    assert_eq!(tab.tool, Tool::Select);
    assert_eq!(tab.camera.x, 10.0);
    assert!(state.capture.is_some());

    // A pending delete confirmation freezes canvas input until it is resolved.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.selection = Selection::Location(LocationId::from("loc-b"));
    key_input(&mut tab, &mut state, Key::Delete);
    assert!(state.pending_delete.is_some());
    let outcome = key_input(&mut tab, &mut state, Key::H);
    assert_eq!(outcome, InputOutcome::default());
    assert_eq!(tab.tool, Tool::Select);
    assert!(state.pending_delete.is_some());
}

#[test]
fn input_escape_cancels_capture_then_draft_then_tool_then_selection() {
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let pin_a = AnchorId::from("pin-a");
    tab.tool = Tool::Road;
    tab.selection = Selection::Anchor(pin_a.clone());
    state.draft = Some(DraftPath::to_cursor(pin_a.clone(), [500.0, 300.0]));
    state.capture = Some(PointerCapture::Pan {
        last_screen: pos2(100.0, 100.0),
        primary: true,
    });

    let outcome = key_input(&mut tab, &mut state, Key::Escape);
    assert!(outcome.repaint);
    assert!(state.capture.is_none());
    assert!(state.draft.is_some(), "Esc cancels the capture first");
    assert_eq!(tab.tool, Tool::Road);
    assert_eq!(tab.selection, Selection::Anchor(pin_a.clone()));

    let outcome = key_input(&mut tab, &mut state, Key::Escape);
    assert!(outcome.repaint);
    assert!(state.draft.is_none(), "then the path draft");
    assert_eq!(tab.tool, Tool::Road);
    assert_eq!(tab.selection, Selection::Anchor(pin_a.clone()));

    let outcome = key_input(&mut tab, &mut state, Key::Escape);
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Select, "then the tool");
    assert_eq!(tab.selection, Selection::Anchor(pin_a.clone()));

    let outcome = key_input(&mut tab, &mut state, Key::Escape);
    assert!(outcome.repaint);
    assert_eq!(tab.selection, Selection::None, "then the selection");

    let outcome = key_input(&mut tab, &mut state, Key::Escape);
    assert!(!outcome.repaint, "nothing left to cancel");

    // Esc during an active drag cancels the transaction and restores the project.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    press_world(&mut tab, &mut state, [990.0, 320.0], SelectModifiers::NONE);
    drag_world(&mut tab, &mut state, [1040.0, 350.0], SelectModifiers::NONE);
    let loc_b = LocationId::from("loc-b");
    let loc = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == loc_b)
        .expect("loc-b");
    assert_eq!((loc.x, loc.y), (750.0, 70.0));
    let outcome = key_input(&mut tab, &mut state, Key::Escape);
    assert!(outcome.repaint);
    assert!(state.capture.is_none());
    assert!(tab.drag.is_none());
    assert!(!tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 0);
    let loc = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == loc_b)
        .expect("loc-b");
    assert_eq!((loc.x, loc.y), (700.0, 40.0));

    // Esc during a marquee cancels the selection rectangle without selecting blocks.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    press_world(&mut tab, &mut state, [1040.0, 20.0], SelectModifiers::SHIFT);
    drag_world(&mut tab, &mut state, [10.0, 500.0], SelectModifiers::SHIFT);
    assert!(state.marquee.is_some());
    let outcome = key_input(&mut tab, &mut state, Key::Escape);
    assert!(outcome.repaint);
    assert!(state.capture.is_none());
    assert!(state.marquee.is_none());
    assert_eq!(tab.selection, Selection::None);
}

#[test]
fn input_marquee_selects_intersecting_blocks_and_ctrl_shift_is_additive() {
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let loc_a = LocationId::from("loc-a");
    let loc_b = LocationId::from("loc-b");
    let note_1 = NoteId::from("note-1");
    let note_2 = NoteId::from("note-2");

    // Shift+drag from empty canvas draws a marquee; release selects intersecting blocks.
    let outcome = press_world(&mut tab, &mut state, [1040.0, 20.0], SelectModifiers::SHIFT);
    assert!(outcome.repaint);
    assert!(matches!(
        state.capture,
        Some(PointerCapture::Marquee {
            additive: false,
            ..
        })
    ));
    assert!(state.marquee.is_none());
    drag_world(&mut tab, &mut state, [10.0, 500.0], SelectModifiers::SHIFT);
    let marquee = state.marquee.expect("marquee rect while dragging");
    assert_close(marquee.x, 10.0, 1e-3);
    assert_close(marquee.y, 20.0, 1e-3);
    assert_close(marquee.width, 1030.0, 1e-3);
    assert_close(marquee.height, 480.0, 1e-3);
    assert_eq!(
        tab.selection,
        Selection::None,
        "selection applies on release"
    );
    release_world(&mut tab, &mut state, [10.0, 500.0], SelectModifiers::SHIFT);
    assert!(state.marquee.is_none());
    assert!(state.capture.is_none());
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(loc_a),
            BlockRef::Location(loc_b),
            BlockRef::Note(note_1),
            BlockRef::Note(note_2),
        ]))
    );
    assert_eq!(tab.history.undo_len(), 0);

    // Ctrl+Shift+marquee adds blocks to the existing selection.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    click_world(&mut tab, &mut state, [990.0, 320.0], SelectModifiers::NONE);
    assert_eq!(
        tab.selection,
        Selection::Location(LocationId::from("loc-b"))
    );
    let additive = SelectModifiers {
        shift: true,
        ctrl: true,
        alt: false,
    };
    press_world(&mut tab, &mut state, [670.0, 500.0], additive);
    assert!(matches!(
        state.capture,
        Some(PointerCapture::Marquee { additive: true, .. })
    ));
    drag_world(&mut tab, &mut state, [410.0, 320.0], additive);
    let marquee = state.marquee.expect("additive marquee");
    assert_close(marquee.x, 410.0, 1e-3);
    assert_close(marquee.y, 320.0, 1e-3);
    assert_close(marquee.width, 260.0, 1e-3);
    assert_close(marquee.height, 180.0, 1e-3);
    release_world(&mut tab, &mut state, [410.0, 320.0], additive);
    assert_eq!(
        tab.selection,
        Selection::Multi(HashSet::from([
            BlockRef::Location(LocationId::from("loc-b")),
            BlockRef::Note(NoteId::from("note-2")),
        ]))
    );
}

#[test]
fn input_point_tool_shows_ghost_and_places_clamped_anchor() {
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let loc_a = LocationId::from("loc-a");

    let outcome = key_input(&mut tab, &mut state, Key::P);
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Point);
    hover_world(&mut tab, &mut state, [150.0, 180.0]);
    let ghost = state.ghost.clone().expect("ghost");
    assert_eq!(ghost.location_id, loc_a);
    assert_close(ghost.u, 0.5, 1e-5);
    assert_close(ghost.v, 0.9, 1e-5);

    let outcome = click_world(&mut tab, &mut state, [150.0, 180.0], SelectModifiers::NONE);
    assert!(outcome.repaint);
    assert!(state.ghost.is_none());
    let toast = outcome.toast.expect("toast");
    assert_eq!(toast.kind, ToastKind::Success);
    assert_eq!(toast.message, "Точка привязана к картинке");
    let location = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == loc_a)
        .expect("loc-a");
    assert_eq!(location.anchors.len(), 3);
    let added = location.anchors.last().expect("new anchor");
    assert_eq!(added.name, "Точка 3");
    assert_close(added.u, 0.5, 1e-4);
    assert_close(added.v, 0.9, 1e-4);
    assert_eq!(tab.selection, Selection::Anchor(added.id.clone()));
    assert_eq!(tab.tool, Tool::Point);
    assert_eq!(tab.history.undo_len(), 1);

    // Clicking the plaque or a note does not place a point.
    let outcome = click_world(&mut tab, &mut state, [20.0, 250.0], SelectModifiers::NONE);
    assert!(!outcome.repaint);
    assert!(outcome.toast.is_none());
    let outcome = click_world(&mut tab, &mut state, [150.0, 100.0], SelectModifiers::NONE);
    assert!(!outcome.repaint);
    assert_eq!(
        tab.project
            .locations
            .iter()
            .find(|location| location.id == loc_a)
            .expect("loc-a")
            .anchors
            .len(),
        3
    );

    // Near the image edge the anchor snaps to the UV margin.
    let outcome = click_world(&mut tab, &mut state, [295.0, 10.0], SelectModifiers::NONE);
    assert!(outcome.repaint);
    let location = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == loc_a)
        .expect("loc-a");
    assert_eq!(location.anchors.len(), 4);
    let added = location.anchors.last().expect("new anchor");
    assert_close(added.u, 1.0 - ANCHOR_UV_MARGIN, 1e-5);
    assert_close(added.v, 0.05, 1e-5);
    assert_eq!(tab.history.undo_len(), 2);
}

#[test]
fn input_road_tool_draft_preview_parallel_paths_and_creation() {
    let pin_a = AnchorId::from("pin-a");
    let pin_b = AnchorId::from("pin-b");
    let pin_c = AnchorId::from("pin-c");

    // Parallel paths are allowed: pin-b -> pin-c is created even though demo
    // paths already connect other anchors on the same locations.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let outcome = key_input(&mut tab, &mut state, Key::R);
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Road);

    // First click on an anchor starts the draft; selection follows the source anchor.
    let outcome = click_world(&mut tab, &mut state, [270.0, 100.0], SelectModifiers::NONE);
    assert!(outcome.repaint);
    assert_eq!(tab.selection, Selection::Anchor(pin_b.clone()));
    let draft = state.draft.clone().expect("draft must start");
    assert_eq!(draft.from, pin_b);
    assert_eq!(draft.to_anchor, None);
    assert_eq!(draft.cursor_world, Some([270.0, 100.0]));
    assert_eq!(state.hover, CanvasHover::default());

    // Hover over empty canvas previews a curve to the cursor.
    let outcome = hover_world(&mut tab, &mut state, [500.0, 300.0]);
    assert!(!outcome.repaint);
    assert_eq!(state.hover.anchor, None);
    let draft = state.draft.clone().expect("draft");
    assert_eq!(draft.to_anchor, None);
    assert_eq!(draft.cursor_world, Some([500.0, 300.0]));

    // Hover over another anchor snaps the preview to it and highlights the target.
    hover_world(&mut tab, &mut state, [850.0, 140.0]);
    assert_eq!(state.hover.anchor, Some(pin_c.clone()));
    let draft = state.draft.clone().expect("draft");
    assert_eq!(draft.to_anchor, Some(pin_c.clone()));
    assert_eq!(draft.cursor_world, None);

    // Hover over the source anchor does not offer a self-loop.
    hover_world(&mut tab, &mut state, [270.0, 100.0]);
    let draft = state.draft.clone().expect("draft");
    assert_eq!(draft.to_anchor, None);
    assert_eq!(draft.cursor_world, Some([270.0, 100.0]));

    // Click on the target anchor creates the path, resets the draft and keeps R active
    // without opening the inline name editor (criterion 1).
    let outcome = click_world(&mut tab, &mut state, [850.0, 140.0], SelectModifiers::NONE);
    assert!(outcome.repaint);
    let toast = outcome.toast.expect("toast");
    assert_eq!(toast.kind, ToastKind::Success);
    assert_eq!(toast.message, "Путь создан");
    assert!(state.draft.is_none());
    assert_eq!(state.hover, CanvasHover::default());
    assert_eq!(tab.tool, Tool::Road, "R stays active after placing a path");
    assert!(
        tab.inline_edit.is_none(),
        "inline name editor must not open"
    );
    assert_eq!(tab.project.paths.len(), 5);
    let new_id = match tab.selection.clone() {
        Selection::Path(id) => id,
        other => panic!("expected Selection::Path, got {other:?}"),
    };
    assert_eq!(tab.history.undo_len(), 1);
    assert!(!tab.history.in_transaction());
    let path = tab
        .project
        .paths
        .iter()
        .find(|path| path.id == new_id)
        .expect("created path");
    assert_eq!(path.from, pin_b);
    assert_eq!(path.to, pin_c);
    assert_eq!(path.name, "Новый путь");
    assert_eq!(path.duration, "");
    assert_eq!(path.travel_hours, DEFAULT_TRAVEL_HOURS);
    assert_eq!(path.kind, PathKind::Road);
    assert_eq!(path.shape, PathShape::Curved);
    assert_eq!(path.routing, PathRouting::Over);
    assert!(!path.bidirectional);
    assert_eq!(path.bend, DEFAULT_BEND);
    assert!(path.waypoints.is_empty());
    assert_eq!(path.z_index, DEFAULT_PATH_Z);
    assert!(!path.hidden);
    assert!(!path.locked);

    // Immediately placing another path between the same pair works: parallel paths
    // are allowed and every placement resets the draft and keeps R active.
    let outcome = click_world(&mut tab, &mut state, [270.0, 100.0], SelectModifiers::NONE);
    assert!(outcome.repaint);
    assert_eq!(
        state.draft.as_ref().map(|d| d.from.clone()),
        Some(pin_b.clone())
    );
    let outcome = click_world(&mut tab, &mut state, [850.0, 140.0], SelectModifiers::NONE);
    assert!(outcome.repaint);
    let toast = outcome.toast.expect("parallel path toast");
    assert_eq!(toast.kind, ToastKind::Success);
    assert_eq!(toast.message, "Путь создан");
    assert!(state.draft.is_none());
    assert_eq!(tab.tool, Tool::Road);
    assert!(tab.inline_edit.is_none());
    assert_eq!(tab.project.paths.len(), 6);
    assert_eq!(tab.history.undo_len(), 2);
    let second_id = match tab.selection.clone() {
        Selection::Path(id) => id,
        other => panic!("expected Selection::Path, got {other:?}"),
    };
    assert_ne!(second_id, new_id);
    let parallel: Vec<_> = tab
        .project
        .paths
        .iter()
        .filter(|path| path.from == pin_b && path.to == pin_c)
        .collect();
    assert_eq!(
        parallel.len(),
        3,
        "demo way-around plus both newly placed parallel paths must coexist"
    );

    // A second placement between pin_a and pin_c is parallel to the existing demo path
    // and applies the active template parameters.
    state.selected_path_template = 2;
    state.path_templates[2] = PathTemplate {
        kind: PathKind::Secret,
        shape: PathShape::Angular,
        routing: PathRouting::Around,
        bidirectional: true,
    };
    let outcome = click_world(&mut tab, &mut state, [60.0, 40.0], SelectModifiers::NONE);
    assert!(outcome.repaint);
    let outcome = click_world(&mut tab, &mut state, [850.0, 140.0], SelectModifiers::NONE);
    assert!(outcome.repaint);
    assert_eq!(
        outcome.toast.expect("template toast").message,
        "Путь создан"
    );
    assert!(state.draft.is_none());
    assert_eq!(tab.tool, Tool::Road);
    assert!(tab.inline_edit.is_none());
    assert_eq!(tab.project.paths.len(), 7);
    assert_eq!(tab.history.undo_len(), 3);
    let Selection::Path(template_id) = tab.selection.clone() else {
        panic!("expected Path selection after template placement");
    };
    let templated = tab
        .project
        .paths
        .iter()
        .find(|path| path.id == template_id)
        .expect("template path");
    assert_eq!(templated.from, pin_a);
    assert_eq!(templated.to, pin_c);
    assert_eq!(templated.kind, PathKind::Secret);
    assert_eq!(templated.shape, PathShape::Angular);
    assert_eq!(templated.routing, PathRouting::Around);
    assert!(templated.bidirectional);
    assert_eq!(
        tab.project
            .paths
            .iter()
            .filter(|path| path.from == pin_a && path.to == pin_c)
            .count(),
        2,
        "existing pin-a -> pin-c path plus the new parallel one"
    );

    // Clicking the source anchor again cancels the draft without creating a path.
    click_world(&mut tab, &mut state, [270.0, 100.0], SelectModifiers::NONE);
    assert!(state.draft.is_some());
    let outcome = click_world(&mut tab, &mut state, [270.0, 100.0], SelectModifiers::NONE);
    assert!(outcome.repaint);
    assert!(state.draft.is_none());
    assert_eq!(tab.project.paths.len(), 7);
    assert_eq!(tab.tool, Tool::Road);
    assert_eq!(tab.selection, Selection::Anchor(pin_b.clone()));

    // Clicking empty canvas cancels an active draft; with no draft it is a no-op.
    click_world(&mut tab, &mut state, [270.0, 100.0], SelectModifiers::NONE);
    assert!(state.draft.is_some());
    let outcome = click_world(&mut tab, &mut state, [1300.0, 700.0], SelectModifiers::NONE);
    assert!(outcome.repaint);
    assert!(state.draft.is_none());
    assert_eq!(tab.selection, Selection::Anchor(pin_b.clone()));
    let outcome = click_world(&mut tab, &mut state, [1300.0, 700.0], SelectModifiers::NONE);
    assert!(!outcome.repaint);
    assert!(state.draft.is_none());

    // Esc cancels the draft but keeps the Road tool active; a second Esc leaves R.
    click_world(&mut tab, &mut state, [270.0, 100.0], SelectModifiers::NONE);
    assert!(state.draft.is_some());
    let outcome = key_input(&mut tab, &mut state, Key::Escape);
    assert!(outcome.repaint);
    assert!(state.draft.is_none());
    assert_eq!(tab.tool, Tool::Road);
    assert_eq!(tab.selection, Selection::Anchor(pin_b.clone()));
    let outcome = key_input(&mut tab, &mut state, Key::Escape);
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Select, "Esc exits the Road tool");
    assert_eq!(tab.selection, Selection::Anchor(pin_b.clone()));

    // Undo removes the three newly created paths and restores the demo state.
    assert!(tab.undo());
    assert!(tab.project.paths.iter().all(|path| path.id != template_id));
    assert!(tab.undo());
    assert!(tab.project.paths.iter().all(|path| path.id != second_id));
    assert!(tab.undo());
    assert!(tab.project.paths.iter().all(|path| path.id != new_id));
    assert_eq!(tab.project.paths.len(), 4);
}

#[test]
fn input_note_tool_creates_note_with_title_focus() {
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let outcome = key_input(&mut tab, &mut state, Key::T);
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Note);
    let notes_before = tab.project.notes.len();
    let outcome = click_world(&mut tab, &mut state, [1100.0, 500.0], SelectModifiers::NONE);
    assert!(outcome.repaint);
    let toast = outcome.toast.expect("toast");
    assert_eq!(toast.kind, ToastKind::Success);
    assert_eq!(
        toast.message,
        "Заметка добавлена — напишите заголовок и текст"
    );
    assert_eq!(tab.project.notes.len(), notes_before + 1);
    assert_eq!(tab.tool, Tool::Select);
    let edit = tab.inline_edit.clone().expect("note title edit");
    let InlineTarget::NoteTitle(new_id) = edit.target.clone() else {
        panic!("expected NoteTitle target, got {:?}", edit.target);
    };
    assert_eq!(edit.original, "Заметка Мастера");
    assert_eq!(edit.text, "Заметка Мастера");
    assert_eq!(tab.selection, Selection::Note(new_id.clone()));
    assert!(tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 1);
    let note = tab
        .project
        .notes
        .iter()
        .find(|note| note.id == new_id)
        .expect("new note");
    assert_eq!(note.title, "Заметка Мастера");
    assert_eq!(note.text, "");
    assert_eq!(note.tone, NoteTone::Parchment);
    assert_eq!((note.x, note.y), (1100.0, 500.0));
    assert_eq!(note.z_index, DEFAULT_BLOCK_Z);
    assert_eq!(note.group_id, None);
    assert_eq!(note.attachment, None);
}

#[test]
fn input_delete_keys_request_confirmation_and_cascade_through_actions() {
    let loc_a = LocationId::from("loc-a");
    let loc_b = LocationId::from("loc-b");
    let note_1 = NoteId::from("note-1");
    let note_2 = NoteId::from("note-2");
    let pin_c = AnchorId::from("pin-c");
    let grp_1 = GroupId::from("grp-1");
    let way_curved = PathId::from("way-curved");

    // Location deletion always asks for confirmation and explains the cascade.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.selection = Selection::Location(loc_a.clone());
    let outcome = key_input(&mut tab, &mut state, Key::Delete);
    assert!(outcome.repaint);
    let pending = state.pending_delete.clone().expect("location confirmation");
    assert_eq!(pending.title, "Удалить локацию «Старый перевал»?");
    assert_eq!(pending.confirm_label, "Удалить локацию");
    assert_eq!(pending.cancel_label, "Отмена");
    assert_eq!(pending.action, DeleteAction::Location(loc_a.clone()));
    assert!(pending.message.contains("2 точки"), "{}", pending.message);
    assert!(pending.message.contains("4 пути"), "{}", pending.message);
    assert!(
        pending
            .message
            .contains("Прикреплённые заметки останутся на полотне."),
        "{}",
        pending.message
    );
    assert_eq!(tab.project.locations.len(), 2);
    assert_eq!(tab.history.undo_len(), 0);

    // A second Delete while the confirmation is open is ignored.
    let outcome = key_input(&mut tab, &mut state, Key::Delete);
    assert_eq!(outcome, InputOutcome::default());
    assert!(state.pending_delete.is_some());

    // Cancel leaves the project untouched.
    let outcome = cancel_pending_delete(&mut state);
    assert!(outcome.repaint);
    assert!(state.pending_delete.is_none());
    assert_eq!(tab.project.locations.len(), 2);
    assert_eq!(tab.history.undo_len(), 0);
    let outcome = cancel_pending_delete(&mut state);
    assert!(!outcome.repaint);

    // Confirm applies the cascade in one history entry; Undo restores it.
    key_input(&mut tab, &mut state, Key::Delete);
    assert!(state.pending_delete.is_some());
    let outcome = confirm_pending_delete(&mut tab, &mut state);
    assert!(outcome.repaint);
    let toast = outcome.toast.expect("toast");
    assert_eq!(toast.kind, ToastKind::Success);
    assert_eq!(toast.message, "Локация удалена");
    assert!(state.pending_delete.is_none());
    assert!(tab.project.locations.iter().all(|loc| loc.id != loc_a));
    assert!(tab.project.paths.is_empty(), "all paths used loc-a anchors");
    let detached = tab
        .project
        .notes
        .iter()
        .find(|note| note.id == note_1)
        .expect("note-1 stays");
    assert!(detached.attachment.is_none());
    assert_eq!((detached.x, detached.y), (30.0, 20.0));
    assert!(
        tab.project.groups.iter().any(|group| group.id == grp_1),
        "group still has note-1"
    );
    assert_eq!(tab.selection, Selection::None);
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(tab.project.locations.len(), 2);
    assert_eq!(tab.project.paths.len(), 4);
    let restored = tab
        .project
        .notes
        .iter()
        .find(|note| note.id == note_1)
        .expect("note-1");
    assert_eq!(
        restored.attachment,
        Some(NoteAttachment::Location {
            location_id: loc_a.clone(),
            u: 0.1,
            v: 0.1,
        })
    );

    // Anchor with attached paths asks for confirmation; without paths it deletes at once.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.selection = Selection::Anchor(pin_c.clone());
    let outcome = key_input(&mut tab, &mut state, Key::Delete);
    assert!(outcome.repaint);
    let pending = state.pending_delete.clone().expect("anchor confirmation");
    assert_eq!(pending.title, "Удалить точку привязки?");
    assert_eq!(pending.confirm_label, "Удалить точку");
    assert_eq!(pending.action, DeleteAction::Anchor(pin_c.clone()));
    assert!(pending.message.contains("2 пути"), "{}", pending.message);
    assert_eq!(tab.project.paths.len(), 4);
    let outcome = confirm_pending_delete(&mut tab, &mut state);
    assert!(outcome.repaint);
    let toast = outcome.toast.expect("toast");
    assert_eq!(toast.message, "Точка и связанные пути удалены");
    assert_eq!(tab.project.paths.len(), 2);
    assert!(
        tab.project
            .paths
            .iter()
            .all(|path| path.from != pin_c && path.to != pin_c)
    );
    assert_eq!(tab.selection, Selection::Location(loc_b.clone()));
    assert_eq!(tab.history.undo_len(), 1);

    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let added = actions::add_anchor(&mut tab, &loc_b, 0.5, 0.5).expect("anchor added");
    tab.history.clear();
    assert_eq!(tab.selection, Selection::Anchor(added.clone()));
    let outcome = key_input(&mut tab, &mut state, Key::Backspace);
    assert!(outcome.repaint);
    assert!(
        state.pending_delete.is_none(),
        "free anchor deletes immediately"
    );
    let toast = outcome.toast.expect("toast");
    assert_eq!(toast.kind, ToastKind::Success);
    assert_eq!(toast.message, "Точка удалена");
    let location = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == loc_b)
        .expect("loc-b");
    assert_eq!(location.anchors.len(), 2);
    assert!(location.anchors.iter().all(|anchor| anchor.id != added));
    assert_eq!(tab.selection, Selection::Location(loc_b.clone()));
    assert_eq!(tab.history.undo_len(), 1);

    // Paths and notes delete immediately with Backspace/Delete.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.selection = Selection::Path(way_curved.clone());
    let outcome = key_input(&mut tab, &mut state, Key::Delete);
    assert!(outcome.repaint);
    assert!(state.pending_delete.is_none());
    assert!(
        outcome
            .toast
            .is_some_and(|toast| toast.message == "Путь удалён")
    );
    assert_eq!(tab.project.paths.len(), 3);
    assert_eq!(tab.history.undo_len(), 1);

    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.selection = Selection::Note(note_2.clone());
    let outcome = key_input(&mut tab, &mut state, Key::Backspace);
    assert!(outcome.repaint);
    assert!(state.pending_delete.is_none());
    assert!(
        outcome
            .toast
            .is_some_and(|toast| toast.message == "Заметка удалена")
    );
    assert!(tab.project.notes.iter().all(|note| note.id != note_2));
    assert_eq!(tab.history.undo_len(), 1);

    // Deleting a group asks for confirmation and removes all members in one transaction.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.selection = Selection::Group(grp_1.clone());
    let outcome = key_input(&mut tab, &mut state, Key::Delete);
    assert!(outcome.repaint);
    let pending = state.pending_delete.clone().expect("group confirmation");
    assert_eq!(pending.title, "Удалить группу «Северный путь»?");
    assert_eq!(pending.confirm_label, "Удалить группу");
    assert_eq!(
        pending.action,
        DeleteAction::Blocks(vec![
            BlockRef::Location(loc_a.clone()),
            BlockRef::Note(note_1.clone()),
        ])
    );
    assert!(pending.message.contains("2 блока"), "{}", pending.message);
    assert_eq!(tab.history.undo_len(), 0);
    let outcome = confirm_pending_delete(&mut tab, &mut state);
    assert!(outcome.repaint);
    let toast = outcome.toast.expect("toast");
    assert_eq!(toast.message, "Выделенные блоки удалены");
    assert!(tab.project.locations.iter().all(|loc| loc.id != loc_a));
    assert!(tab.project.notes.iter().all(|note| note.id != note_1));
    assert!(tab.project.groups.is_empty());
    assert!(tab.project.paths.is_empty());
    assert_eq!(tab.selection, Selection::None);
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(tab.project.locations.len(), 2);
    assert_eq!(tab.project.notes.len(), 2);
    assert_eq!(tab.project.paths.len(), 4);
    assert_eq!(tab.project.groups.len(), 1);

    // Deleting a multi selection of blocks is also one confirmed transaction.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.select_blocks(
        [
            BlockRef::Location(loc_b.clone()),
            BlockRef::Note(note_2.clone()),
        ],
        false,
    );
    let outcome = key_input(&mut tab, &mut state, Key::Delete);
    assert!(outcome.repaint);
    let pending = state.pending_delete.clone().expect("multi confirmation");
    assert_eq!(pending.title, "Удалить выбранные блоки?");
    assert_eq!(pending.confirm_label, "Удалить выбранное");
    assert_eq!(
        pending.action,
        DeleteAction::Blocks(vec![
            BlockRef::Location(loc_b.clone()),
            BlockRef::Note(note_2.clone()),
        ])
    );
    assert!(pending.message.contains("2 блока"), "{}", pending.message);
    let outcome = confirm_pending_delete(&mut tab, &mut state);
    assert!(outcome.repaint);
    assert!(tab.project.locations.iter().all(|loc| loc.id != loc_b));
    assert!(tab.project.notes.iter().all(|note| note.id != note_2));
    assert!(tab.project.paths.is_empty());
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(tab.project.locations.len(), 2);
    assert_eq!(tab.project.notes.len(), 2);
    assert_eq!(tab.project.paths.len(), 4);

    // Delete with nothing selected does nothing.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let outcome = key_input(&mut tab, &mut state, Key::Delete);
    assert_eq!(outcome, InputOutcome::default());
    assert!(state.pending_delete.is_none());
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn input_hotkeys_undo_redo_group_layer_fit_and_file_intents() {
    let way_curved = PathId::from("way-curved");
    let loc_a = LocationId::from("loc-a");
    let loc_b = LocationId::from("loc-b");
    let note_1 = NoteId::from("note-1");
    let note_2 = NoteId::from("note-2");
    let grp_1 = GroupId::from("grp-1");

    // Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y undo and redo input-driven changes.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.selection = Selection::Path(way_curved.clone());
    key_input(&mut tab, &mut state, Key::Delete);
    assert!(tab.project.paths.iter().all(|path| path.id != way_curved));
    assert_eq!(tab.history.undo_len(), 1);
    let outcome = key_with_input(&mut tab, &mut state, CanvasKey::ctrl(Key::Z));
    assert!(outcome.repaint);
    assert!(tab.project.paths.iter().any(|path| path.id == way_curved));
    assert_eq!(tab.history.undo_len(), 0);
    assert_eq!(tab.history.redo_len(), 1);
    let outcome = key_with_input(&mut tab, &mut state, CanvasKey::ctrl_shift(Key::Z));
    assert!(outcome.repaint);
    assert!(tab.project.paths.iter().all(|path| path.id != way_curved));
    assert_eq!(tab.history.redo_len(), 0);
    let outcome = key_with_input(&mut tab, &mut state, CanvasKey::ctrl(Key::Z));
    assert!(outcome.repaint);
    assert!(tab.project.paths.iter().any(|path| path.id == way_curved));
    let outcome = key_with_input(&mut tab, &mut state, CanvasKey::ctrl(Key::Y));
    assert!(outcome.repaint);
    assert!(tab.project.paths.iter().all(|path| path.id != way_curved));

    let mut tab = input_tab();
    let mut state = CanvasState::new();
    for key in [
        CanvasKey::ctrl(Key::Z),
        CanvasKey::ctrl_shift(Key::Z),
        CanvasKey::ctrl(Key::Y),
    ] {
        let outcome = key_with_input(&mut tab, &mut state, key);
        assert!(!outcome.repaint, "{key:?}");
    }
    assert_eq!(tab.history.undo_len(), 0);
    assert_eq!(tab.history.redo_len(), 0);

    // Ctrl+G groups the selected blocks; Ctrl+Shift+G ungroups them.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.select_blocks(
        [
            BlockRef::Location(loc_b.clone()),
            BlockRef::Note(note_2.clone()),
        ],
        false,
    );
    let outcome = key_with_input(&mut tab, &mut state, CanvasKey::ctrl(Key::G));
    assert!(outcome.repaint);
    let toast = outcome.toast.expect("group toast");
    assert_eq!(toast.kind, ToastKind::Success);
    assert_eq!(toast.message, "Блоки сгруппированы");
    assert_eq!(tab.project.groups.len(), 2);
    let new_group = tab
        .project
        .groups
        .iter()
        .find(|group| group.id != grp_1)
        .expect("new group");
    assert_eq!(new_group.name, "Группа 1");
    assert_eq!(new_group.color, GroupColor::Mint);
    assert_eq!(tab.selection, Selection::Group(new_group.id.clone()));
    let new_group_id = new_group.id.clone();
    assert_eq!(tab.history.undo_len(), 1);
    let outcome = key_with_input(&mut tab, &mut state, CanvasKey::ctrl_shift(Key::G));
    assert!(outcome.repaint);
    let toast = outcome.toast.expect("ungroup toast");
    assert_eq!(toast.kind, ToastKind::Success);
    assert_eq!(toast.message, "Группа разгруппирована");
    assert_eq!(tab.project.groups.len(), 1);
    assert!(
        tab.project
            .groups
            .iter()
            .all(|group| group.id != new_group_id)
    );
    assert_eq!(tab.selection, Selection::None);
    assert_eq!(
        tab.project
            .locations
            .iter()
            .find(|location| location.id == loc_b)
            .expect("loc-b")
            .group_id,
        None
    );
    assert_eq!(tab.history.undo_len(), 2);

    // Grouping a single block fails with an alert toast and no history entry.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.selection = Selection::Location(loc_b.clone());
    let outcome = key_with_input(&mut tab, &mut state, CanvasKey::ctrl(Key::G));
    assert!(!outcome.repaint);
    let toast = outcome.toast.expect("group error toast");
    assert_eq!(toast.kind, ToastKind::Alert);
    assert_eq!(toast.message, "для группы нужно не менее двух блоков");
    assert_eq!(tab.project.groups.len(), 1);
    assert_eq!(tab.history.undo_len(), 0);

    // Ungrouping without a selected group is a no-op.
    let outcome = key_with_input(&mut tab, &mut state, CanvasKey::ctrl_shift(Key::G));
    assert!(!outcome.repaint);
    assert!(outcome.toast.is_none());

    // ]/[ move one layer step; Ctrl+]/Ctrl+[ move to the top/bottom.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.selection = Selection::Note(note_1.clone());
    let initial = actions::layer_order(&tab.project);
    assert_eq!(
        initial,
        vec![
            LayerRef::Location(loc_a.clone()),
            LayerRef::Location(loc_b.clone()),
            LayerRef::Note(note_1.clone()),
            LayerRef::Note(note_2.clone()),
            LayerRef::Path(way_curved.clone()),
            LayerRef::Path(PathId::from("way-flex")),
            LayerRef::Path(PathId::from("way-angular")),
            LayerRef::Path(PathId::from("way-around")),
        ]
    );
    let outcome = key_input(&mut tab, &mut state, Key::CloseBracket);
    assert!(outcome.repaint);
    let order = actions::layer_order(&tab.project);
    assert_eq!(
        order,
        vec![
            LayerRef::Location(loc_a.clone()),
            LayerRef::Location(loc_b.clone()),
            LayerRef::Note(note_2.clone()),
            LayerRef::Note(note_1.clone()),
            LayerRef::Path(way_curved.clone()),
            LayerRef::Path(PathId::from("way-flex")),
            LayerRef::Path(PathId::from("way-angular")),
            LayerRef::Path(PathId::from("way-around")),
        ]
    );
    assert_eq!(tab.history.undo_len(), 1);
    let outcome = key_input(&mut tab, &mut state, Key::OpenBracket);
    assert!(outcome.repaint);
    assert_eq!(actions::layer_order(&tab.project), initial);
    assert_eq!(tab.history.undo_len(), 2);
    let outcome = key_with_input(&mut tab, &mut state, CanvasKey::ctrl(Key::CloseBracket));
    assert!(outcome.repaint);
    let order = actions::layer_order(&tab.project);
    assert_eq!(order.last(), Some(&LayerRef::Note(note_1.clone())));
    assert_eq!(tab.history.undo_len(), 3);
    let outcome = key_with_input(&mut tab, &mut state, CanvasKey::ctrl(Key::OpenBracket));
    assert!(outcome.repaint);
    let order = actions::layer_order(&tab.project);
    assert_eq!(order.first(), Some(&LayerRef::Note(note_1.clone())));
    assert_eq!(tab.history.undo_len(), 4);

    // F fits the atlas into the viewport; a second press is a no-op.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.camera = Camera::new(50.0, 60.0, 0.8);
    let mut expected = Camera::default();
    expected.fit_view(
        project_bounds(&tab.project).expect("demo bounds"),
        [1440.0, 900.0],
    );
    let outcome = key_input(&mut tab, &mut state, Key::F);
    assert!(outcome.repaint);
    assert_eq!(tab.camera, expected);
    let outcome = key_input(&mut tab, &mut state, Key::F);
    assert!(!outcome.repaint);

    // +/− (and =) zoom around the viewport centre.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let outcome = key_input(&mut tab, &mut state, Key::Plus);
    assert!(outcome.repaint);
    assert_close(tab.camera.zoom, 1.15, 1e-5);
    let outcome = key_input(&mut tab, &mut state, Key::Minus);
    assert!(outcome.repaint);
    assert_close(tab.camera.zoom, 1.0, 1e-5);
    let outcome = key_input(&mut tab, &mut state, Key::Equals);
    assert!(outcome.repaint);
    assert_close(tab.camera.zoom, 1.15, 1e-5);
    tab.camera.zoom = MAX_ZOOM;
    let outcome = key_input(&mut tab, &mut state, Key::Plus);
    assert!(!outcome.repaint, "zoom is clamped at MAX_ZOOM");
    assert_eq!(tab.camera.zoom, MAX_ZOOM);

    // Ctrl+S / Ctrl+O only report intents; the project and history stay untouched.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let before = tab.project.clone();
    let outcome = key_with_input(&mut tab, &mut state, CanvasKey::ctrl(Key::S));
    assert!(outcome.save_requested);
    assert!(!outcome.open_requested);
    assert!(!outcome.repaint);
    assert!(outcome.toast.is_none());
    let outcome = key_with_input(&mut tab, &mut state, CanvasKey::ctrl(Key::O));
    assert!(outcome.open_requested);
    assert!(!outcome.save_requested);
    assert!(!outcome.repaint);
    assert_eq!(tab.project, before);
    assert_eq!(tab.history.undo_len(), 0);
    let captured = CanvasInput {
        keys: vec![CanvasKey::ctrl(Key::S), CanvasKey::ctrl(Key::O)],
        keyboard_captured: true,
        ..CanvasInput::default()
    };
    let outcome = handle_canvas_input(&mut tab, &mut state, input_viewport(), &captured);
    assert!(!outcome.save_requested);
    assert!(!outcome.open_requested);
    let alt_s = CanvasKey {
        key: Key::S,
        ctrl: true,
        shift: false,
        alt: true,
    };
    let outcome = key_with_input(&mut tab, &mut state, alt_s);
    assert!(!outcome.save_requested);
}

#[test]
fn input_secondary_click_targets_objects_and_preserves_canvas_selection() {
    let loc_a = LocationId::from("loc-a");
    let loc_b = LocationId::from("loc-b");
    let note_2 = NoteId::from("note-2");
    let pin_a = AnchorId::from("pin-a");
    let way_around = PathId::from("way-around");
    let way_flex = PathId::from("way-flex");
    let grp_1 = GroupId::from("grp-1");

    // Standalone location: selects it and opens its menu at the cursor.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let pointer = screen_at(&tab, [990.0, 320.0]);
    let input = CanvasInput::secondary_click(pointer, SelectModifiers::NONE);
    let outcome = handle_canvas_input(&mut tab, &mut state, input_viewport(), &input);
    assert!(outcome.repaint);
    assert_eq!(tab.selection, Selection::Location(loc_b.clone()));
    let menu = state.context_menu.clone().expect("location menu");
    assert_eq!(menu.target, ContextTarget::Location(loc_b.clone()));
    assert_eq!(menu.screen_pos, pointer);
    assert_eq!(menu.highlighted, Some(0));
    assert!(menu.fresh);
    assert_eq!(state.hover, CanvasHover::default());

    // Note target.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let pointer = screen_at(&tab, [470.0, 380.0]);
    let input = CanvasInput::secondary_click(pointer, SelectModifiers::NONE);
    handle_canvas_input(&mut tab, &mut state, input_viewport(), &input);
    assert_eq!(tab.selection, Selection::Note(note_2.clone()));
    let menu = state.context_menu.clone().expect("note menu");
    assert_eq!(menu.target, ContextTarget::Note(note_2.clone()));

    // Anchor target.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let pointer = screen_at(&tab, [60.0, 40.0]);
    let input = CanvasInput::secondary_click(pointer, SelectModifiers::NONE);
    handle_canvas_input(&mut tab, &mut state, input_viewport(), &input);
    assert_eq!(tab.selection, Selection::Anchor(pin_a.clone()));
    let menu = state.context_menu.clone().expect("anchor menu");
    assert_eq!(menu.target, ContextTarget::Anchor(pin_a.clone()));

    // Path target (line midpoint).
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let midpoint = path_midpoint(&tab.project, &way_around);
    let pointer = screen_at(&tab, midpoint);
    let input = CanvasInput::secondary_click(pointer, SelectModifiers::NONE);
    handle_canvas_input(&mut tab, &mut state, input_viewport(), &input);
    assert_eq!(tab.selection, Selection::Path(way_around.clone()));
    let menu = state.context_menu.clone().expect("path menu");
    assert_eq!(menu.target, ContextTarget::Path(way_around.clone()));

    // Waypoint marker of the selected Flex path targets the path.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.selection = Selection::Path(way_flex.clone());
    let a = anchor_world_pos_by_id(&tab.project, &AnchorId::from("pin-b")).expect("pin-b");
    let b = anchor_world_pos_by_id(&tab.project, &AnchorId::from("pin-d")).expect("pin-d");
    let waypoints = resolved_waypoint_positions(a, b, PathShape::Flex, &[]);
    let pointer = screen_at(&tab, waypoints[0]);
    let input = CanvasInput::secondary_click(pointer, SelectModifiers::NONE);
    handle_canvas_input(&mut tab, &mut state, input_viewport(), &input);
    assert_eq!(tab.selection, Selection::Path(way_flex.clone()));
    let menu = state.context_menu.clone().expect("waypoint path menu");
    assert_eq!(menu.target, ContextTarget::Path(way_flex.clone()));

    // Resize handle of the selected standalone location targets that location.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.selection = Selection::Location(loc_b.clone());
    let pointer = screen_at(&tab, [1000.0, 240.0]);
    let input = CanvasInput::secondary_click(pointer, SelectModifiers::NONE);
    handle_canvas_input(&mut tab, &mut state, input_viewport(), &input);
    assert_eq!(tab.selection, Selection::Location(loc_b.clone()));
    let menu = state.context_menu.clone().expect("resize handle menu");
    assert_eq!(menu.target, ContextTarget::Location(loc_b.clone()));
    assert!(tab.drag.is_none());

    // Group member selects the group; Alt selects the individual block.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let pointer = screen_at(&tab, [20.0, 250.0]);
    let input = CanvasInput::secondary_click(pointer, SelectModifiers::NONE);
    handle_canvas_input(&mut tab, &mut state, input_viewport(), &input);
    assert_eq!(tab.selection, Selection::Group(grp_1.clone()));
    let menu = state.context_menu.clone().expect("group menu");
    assert_eq!(menu.target, ContextTarget::Group(grp_1.clone()));
    assert_eq!(menu.name, "Северный путь");

    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let pointer = screen_at(&tab, [20.0, 250.0]);
    let input = CanvasInput::secondary_click(pointer, SelectModifiers::ALT);
    handle_canvas_input(&mut tab, &mut state, input_viewport(), &input);
    assert_eq!(tab.selection, Selection::Location(loc_a.clone()));
    let menu = state.context_menu.clone().expect("alt location menu");
    assert_eq!(menu.target, ContextTarget::Location(loc_a.clone()));

    // Right-clicking a member of an existing multi selection keeps the multi menu.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.select_blocks(
        [
            BlockRef::Location(loc_b.clone()),
            BlockRef::Note(note_2.clone()),
        ],
        false,
    );
    let selection = tab.selection.clone();
    let pointer = screen_at(&tab, [990.0, 320.0]);
    let input = CanvasInput::secondary_click(pointer, SelectModifiers::NONE);
    handle_canvas_input(&mut tab, &mut state, input_viewport(), &input);
    assert_eq!(tab.selection, selection);
    let menu = state.context_menu.clone().expect("multi menu");
    assert_eq!(menu.name, "2 блока");
    assert!(matches!(menu.target, ContextTarget::Multi(_)));

    // Empty canvas keeps the current selection and opens the canvas menu.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    tab.selection = Selection::Location(loc_b.clone());
    let pointer = screen_at(&tab, [1300.0, 700.0]);
    let input = CanvasInput::secondary_click(pointer, SelectModifiers::NONE);
    handle_canvas_input(&mut tab, &mut state, input_viewport(), &input);
    assert_eq!(tab.selection, Selection::Location(loc_b.clone()));
    let menu = state.context_menu.clone().expect("canvas menu");
    assert_eq!(
        menu.target,
        ContextTarget::Canvas {
            world: [1300.0, 700.0]
        }
    );
    assert!(menu.items.iter().any(|item| item.label == "Наверх"));
    assert!(
        menu.items
            .iter()
            .any(|item| item.label == "Создать заметку здесь")
    );
}

#[test]
fn input_context_menu_keyboard_navigation_and_command_execution() {
    let loc_b = LocationId::from("loc-b");
    let mut tab = input_tab();
    let mut state = CanvasState::new();

    let open = |tab: &mut AtlasTab, state: &mut CanvasState, world: [f32; 2]| {
        let pointer = screen_at(tab, world);
        let input = CanvasInput::secondary_click(pointer, SelectModifiers::NONE);
        handle_canvas_input(tab, state, input_viewport(), &input)
    };
    open(&mut tab, &mut state, [990.0, 320.0]);
    assert_eq!(
        state
            .context_menu
            .as_ref()
            .and_then(|menu| menu.highlighted),
        Some(0)
    );

    // Arrow keys move the highlight and request a repaint.
    let outcome = key_input(&mut tab, &mut state, Key::ArrowDown);
    assert!(outcome.repaint);
    let menu = state.context_menu.clone().expect("menu stays open");
    assert_eq!(menu.highlighted, Some(1));
    assert_eq!(
        menu.highlighted_command(),
        Some(&ContextCommand::SetLocationHidden(loc_b.clone(), true))
    );
    let outcome = key_input(&mut tab, &mut state, Key::End);
    assert!(outcome.repaint);
    let menu = state.context_menu.clone().expect("menu stays open");
    assert_eq!(menu.highlighted, Some(13));
    assert_eq!(
        menu.highlighted_command(),
        Some(&ContextCommand::DeleteLocation(loc_b.clone()))
    );
    key_input(&mut tab, &mut state, Key::Home);
    assert_eq!(
        state
            .context_menu
            .as_ref()
            .and_then(|menu| menu.highlighted),
        Some(0)
    );

    // Pointer input on the canvas is ignored while the menu is open.
    let outcome = click_world(&mut tab, &mut state, [20.0, 250.0], SelectModifiers::NONE);
    assert_eq!(outcome, InputOutcome::default());
    assert_eq!(tab.selection, Selection::Location(loc_b.clone()));
    assert!(state.context_menu.is_some());

    // Captured keyboard leaves the menu untouched.
    let captured = CanvasInput {
        keys: vec![
            CanvasKey::plain(Key::ArrowDown),
            CanvasKey::plain(Key::Escape),
        ],
        keyboard_captured: true,
        ..CanvasInput::default()
    };
    let outcome = handle_canvas_input(&mut tab, &mut state, input_viewport(), &captured);
    assert_eq!(outcome, InputOutcome::default());
    assert_eq!(
        state
            .context_menu
            .as_ref()
            .and_then(|menu| menu.highlighted),
        Some(0)
    );

    // Enter executes the highlighted command through the shared actions.
    let outcome = key_input(&mut tab, &mut state, Key::Enter);
    assert!(outcome.repaint);
    assert!(outcome.reveal_inspector);
    assert!(state.context_menu.is_none());
    assert_eq!(tab.selection, Selection::Location(loc_b.clone()));
    assert_eq!(tab.history.undo_len(), 0);

    // Esc closes without executing anything.
    open(&mut tab, &mut state, [990.0, 320.0]);
    let outcome = key_input(&mut tab, &mut state, Key::Escape);
    assert!(outcome.repaint);
    assert!(state.context_menu.is_none());
    assert!(!outcome.reveal_inspector);
    assert_eq!(tab.history.undo_len(), 0);

    // Tab closes the menu too.
    open(&mut tab, &mut state, [990.0, 320.0]);
    let outcome = key_input(&mut tab, &mut state, Key::Tab);
    assert!(outcome.repaint);
    assert!(state.context_menu.is_none());

    // Any other key closes the menu as well.
    open(&mut tab, &mut state, [990.0, 320.0]);
    let outcome = key_input(&mut tab, &mut state, Key::A);
    assert!(outcome.repaint);
    assert!(state.context_menu.is_none());

    // Canvas menu: Enter on "Создать заметку здесь" creates a note at the click point
    // and opens the inline title editor.
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    open(&mut tab, &mut state, [1300.0, 700.0]);
    let menu = state.context_menu.clone().expect("canvas menu");
    assert_eq!(
        menu.highlighted_command(),
        Some(&ContextCommand::CreateNoteAt {
            world: [1300.0, 700.0]
        })
    );
    let notes_before = tab.project.notes.len();
    let outcome = key_input(&mut tab, &mut state, Key::Enter);
    assert!(outcome.repaint);
    assert_eq!(tab.project.notes.len(), notes_before + 1);
    assert!(state.context_menu.is_none());
    let toast = outcome.toast.expect("note toast");
    assert_eq!(toast.kind, ToastKind::Success);
    assert_eq!(
        toast.message,
        "Заметка добавлена — напишите заголовок и текст"
    );
    let edit = tab.inline_edit.clone().expect("note title editor");
    let InlineTarget::NoteTitle(new_id) = edit.target.clone() else {
        panic!("expected NoteTitle, got {:?}", edit.target);
    };
    assert_eq!(tab.selection, Selection::Note(new_id.clone()));
    let note = tab
        .project
        .notes
        .iter()
        .find(|note| note.id == new_id)
        .expect("new note");
    assert_eq!((note.x, note.y), (1300.0, 700.0));
}

#[test]
fn input_read_canvas_input_normalises_events_and_captures_keyboard_in_inline_edit() {
    let ctx = Context::default();
    let pointer = pos2(400.0, 300.0);
    let raw = RawInput {
        events: vec![
            Event::PointerMoved(pointer),
            Event::PointerButton {
                pos: pointer,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, 24.0),
                phase: TouchPhase::Move,
                source: MouseWheelSource::Unknown,
                modifiers: Modifiers::NONE,
            },
            Event::Key {
                key: Key::V,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            Event::Key {
                key: Key::Z,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::CTRL,
            },
        ],
        ..input()
    };
    let (allowed, blocked, captured) = run_ui_cleared(&ctx, raw, |ui| {
        let allowed = ctx.input(|state| CanvasInput::from_input_state(state, true));
        let blocked = ctx.input(|state| CanvasInput::from_input_state(state, false));
        let mut tab = input_tab();
        tab.inline_edit = Some(InlineEdit {
            target: InlineTarget::LocationTitle(LocationId::from("loc-a")),
            original: "Старый перевал".to_owned(),
            text: "Черновик".to_owned(),
        });
        let captured = read_canvas_input(ui.ctx(), input_viewport(), &tab, &CanvasState::new());
        (allowed, blocked, captured)
    });
    assert_eq!(allowed.pointer, Some(pointer));
    assert!(allowed.primary_pressed);
    assert!(allowed.primary_down);
    assert!(!allowed.primary_released);
    assert!(
        allowed.scroll_delta_y > 0.0,
        "wheel up must arrive as a positive delta, got {}",
        allowed.scroll_delta_y
    );
    assert_eq!(
        allowed.keys,
        vec![CanvasKey::plain(Key::V), CanvasKey::ctrl(Key::Z)]
    );
    assert!(!allowed.keyboard_captured);

    assert!(blocked.pointer.is_none());
    assert!(!blocked.primary_pressed);
    assert!(!blocked.primary_down);
    assert_eq!(blocked.scroll_delta_y, 0.0);
    assert_eq!(blocked.keys, allowed.keys);

    assert!(captured.keyboard_captured);
    assert!(captured.keys.is_empty());
    assert!(!captured.space_down);
}

// ----------------------------------------------------------------------
// Task 10: панель инструментов (модель, раскладка, подсказки, headless-клики)
// ----------------------------------------------------------------------

#[test]
fn tool_dock_buttons_and_hints_match_the_plan() {
    assert_eq!(DOCK_WIDTH, 48.0);
    assert_eq!(STATUS_BAR_HEIGHT, 28.0);
    assert_eq!(DOCK_BUTTON, 36.0);
    assert_eq!(DOCK_PADDING, 6.0);
    assert_eq!(DOCK_GAP, 4.0);
    assert_eq!(DOCK_ICON_SIZE, 18.0);
    assert_eq!(DOCK_SEPARATOR_HEIGHT, 9.0);
    assert_eq!(DOCK_SEPARATOR_WIDTH, 24.0);
    assert_eq!(STATUS_BUTTON_HEIGHT, 24.0);
    assert_eq!(ZOOM_BUTTON, 24.0);
    assert_eq!(ZOOM_LABEL_WIDTH, 52.0);
    assert_eq!(STATUS_ICON_SIZE, 16.0);
    assert_eq!(FIT_BUTTON_PADDING, 8.0);
    assert_eq!(STATUS_PADDING, 8.0);
    assert_eq!(STATUS_GAP, 2.0);
    assert_eq!(STATUS_PROGRESS_GAP, 12.0);
    assert_eq!(STATUS_HINT_GAP, 12.0);
    assert_eq!(ADD_IMAGE_LABEL, "Добавить изображение");
    assert_eq!(TOOL_BUTTONS.len(), 5);
    let tools: Vec<Tool> = TOOL_BUTTONS.iter().map(|button| button.tool).collect();
    assert_eq!(
        tools,
        vec![
            Tool::Select,
            Tool::Hand,
            Tool::Point,
            Tool::Road,
            Tool::Note
        ]
    );
    let labels: Vec<&str> = TOOL_BUTTONS.iter().map(|button| button.label).collect();
    assert_eq!(
        labels,
        vec![
            "Выбор",
            "Панорама",
            "Точка привязки",
            "Путь со стрелкой",
            "Заметка Мастера",
        ]
    );
    let shortcuts: Vec<&str> = TOOL_BUTTONS.iter().map(|button| button.shortcut).collect();
    assert_eq!(shortcuts, vec!["V", "H", "P", "R", "T"]);

    assert_eq!(
        hint_text(Tool::Select, false, true),
        "Тяните карточки · угол рамки — размер · Space — панорама"
    );
    assert_eq!(
        hint_text(Tool::Hand, false, true),
        "Тяните полотно · колесо мыши — масштаб"
    );
    assert_eq!(
        hint_text(Tool::Point, false, true),
        "Кликните по картинке, чтобы поставить точку · Esc — выйти"
    );
    assert_eq!(
        hint_text(Tool::Road, true, true),
        "Теперь выберите конечную точку на локации · Esc — отменить"
    );
    assert_eq!(
        hint_text(Tool::Road, true, false),
        "Теперь выберите конечную точку на локации · Esc — отменить"
    );
    assert_eq!(
        hint_text(Tool::Road, false, false),
        "Сначала добавьте локацию и поставьте на ней точку привязки"
    );
    assert_eq!(
        hint_text(Tool::Road, false, true),
        "Выберите начальную точку на локации · Esc — выйти"
    );
    assert_eq!(
        hint_text(Tool::Note, false, true),
        "Кликните по свободному месту полотна, чтобы добавить заметку · Esc — выйти"
    );
}

fn click_ui_with(
    ctx: &Context,
    pointer: Pos2,
    mut run: impl FnMut(&mut egui::Ui) -> InputOutcome,
) -> InputOutcome {
    let press = RawInput {
        events: vec![
            Event::PointerMoved(pointer),
            Event::PointerButton {
                pos: pointer,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
        ..input()
    };
    let _ = run_ui_cleared(ctx, press, |ui| run(ui));
    let release = RawInput {
        events: vec![Event::PointerButton {
            pos: pointer,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
        ..input()
    };
    run_ui_cleared(ctx, release, |ui| run(ui))
}

#[test]
fn show_tool_dock_headless_renders_and_handles_clicks() {
    let ctx = headless_ctx();
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let rect = Rect::from_min_size(pos2(0.0, 80.0), vec2(DOCK_WIDTH, 792.0));
    let run = |ui: &mut egui::Ui, tab: &mut AtlasTab, state: &mut CanvasState| -> InputOutcome {
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            show_tool_dock(ui, tab, state)
        })
        .inner
    };

    // A plain frame renders dock buttons, the separator and "Добавить изображение".
    let outcome = run_ui_cleared(&ctx, input(), |ui| run(ui, &mut tab, &mut state));
    assert_eq!(outcome, InputOutcome::default());
    assert_eq!(tab.tool, Tool::Select);

    // Buttons are 36x36 at 6 px padding with a 4 px vertical gap.
    let center_x = rect.left() + DOCK_PADDING + DOCK_BUTTON * 0.5;
    let button_y = |index: usize| {
        rect.top() + DOCK_PADDING + DOCK_BUTTON * 0.5 + index as f32 * (DOCK_BUTTON + DOCK_GAP)
    };
    for (index, tool) in [
        (1usize, Tool::Hand),
        (2, Tool::Point),
        (3, Tool::Road),
        (4, Tool::Note),
        (0, Tool::Select),
    ] {
        let outcome = click_ui_with(&ctx, pos2(center_x, button_y(index)), |ui| {
            run(ui, &mut tab, &mut state)
        });
        assert!(outcome.repaint, "button {index}");
        assert_eq!(tab.tool, tool, "button {index}");
    }
    let outcome = click_ui_with(&ctx, pos2(center_x, button_y(0)), |ui| {
        run(ui, &mut tab, &mut state)
    });
    assert!(!outcome.repaint, "clicking the active tool is a no-op");
    assert_eq!(tab.tool, Tool::Select);

    // "Добавить изображение" sits below the separator and only reports the intent.
    let add_image_y = rect.top()
        + DOCK_PADDING
        + 5.0 * (DOCK_BUTTON + DOCK_GAP)
        + DOCK_SEPARATOR_HEIGHT
        + DOCK_GAP
        + DOCK_BUTTON * 0.5;
    let outcome = click_ui_with(&ctx, pos2(center_x, add_image_y), |ui| {
        run(ui, &mut tab, &mut state)
    });
    assert!(outcome.add_image_requested);
    assert!(outcome.repaint);
    assert_eq!(tab.tool, Tool::Select);
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn show_status_bar_headless_handles_zoom_and_progress() {
    let ctx = headless_ctx();
    let mut tab = input_tab();
    let state = CanvasState::new();
    let viewport = input_viewport();
    let bar = Rect::from_min_size(pos2(0.0, 872.0), vec2(1440.0, STATUS_BAR_HEIGHT));

    let (fit_text_w, progress_text_w) = run_ui_cleared(&ctx, input(), |ui| {
        let fit = ui
            .painter()
            .layout_no_wrap(
                "Вписать".to_owned(),
                FontRole::SansMedium.font_id(11.5),
                Color32::WHITE,
            )
            .size()
            .x;
        let progress = ui
            .painter()
            .layout_no_wrap(
                "AVIF 2 из 5".to_owned(),
                FontRole::Mono.font_id(11.0),
                Color32::WHITE,
            )
            .size()
            .x;
        (fit, progress)
    });
    let fit_w = (fit_text_w + FIT_BUTTON_PADDING * 2.0).max(ZOOM_BUTTON);
    let zoom_w =
        ZOOM_BUTTON + STATUS_GAP + ZOOM_LABEL_WIDTH + STATUS_GAP + ZOOM_BUTTON + STATUS_GAP + fit_w;
    let progress_w = progress_text_w + STATUS_PROGRESS_GAP;
    let controls_left = bar.right() - STATUS_PADDING - (progress_w + zoom_w) + progress_w;
    let control_y =
        bar.top() + (STATUS_BAR_HEIGHT - STATUS_BUTTON_HEIGHT) * 0.5 + STATUS_BUTTON_HEIGHT * 0.5;
    let minus_x = controls_left + ZOOM_BUTTON * 0.5;
    let label_x = controls_left + ZOOM_BUTTON + STATUS_GAP + ZOOM_LABEL_WIDTH * 0.5;
    let plus_x = controls_left
        + ZOOM_BUTTON
        + STATUS_GAP
        + ZOOM_LABEL_WIDTH
        + STATUS_GAP
        + ZOOM_BUTTON * 0.5;

    let run = |ui: &mut egui::Ui,
               rect: Rect,
               tab: &mut AtlasTab,
               state: &CanvasState,
               encoding: Option<(usize, usize)>|
     -> InputOutcome {
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            show_status_bar(ui, tab, state, viewport, encoding)
        })
        .inner
    };

    // A plain frame renders the hint, progress and zoom controls without a panic.
    let outcome = run_ui_cleared(&ctx, input(), |ui| {
        run(ui, bar, &mut tab, &state, Some((2, 5)))
    });
    assert_eq!(outcome, InputOutcome::default());

    // Zoom controls stay aligned and clickable while AVIF progress is shown.
    let outcome = click_ui_with(&ctx, pos2(plus_x, control_y), |ui| {
        run(ui, bar, &mut tab, &state, Some((2, 5)))
    });
    assert!(outcome.repaint);
    assert_close(tab.camera.zoom, 1.15, 1e-4);
    let outcome = click_ui_with(&ctx, pos2(label_x, control_y), |ui| {
        run(ui, bar, &mut tab, &state, Some((2, 5)))
    });
    assert!(outcome.repaint);
    assert_close(tab.camera.zoom, 1.0, 1e-4);
    let outcome = click_ui_with(&ctx, pos2(minus_x, control_y), |ui| {
        run(ui, bar, &mut tab, &state, Some((2, 5)))
    });
    assert!(outcome.repaint);
    assert_close(tab.camera.zoom, 1.0 / 1.15, 1e-4);
    let outcome = click_ui_with(&ctx, pos2(label_x, control_y), |ui| {
        run(ui, bar, &mut tab, &state, Some((2, 5)))
    });
    assert!(outcome.repaint);
    assert_close(tab.camera.zoom, 1.0, 1e-4);
    let outcome = click_ui_with(&ctx, pos2(label_x, control_y), |ui| {
        run(ui, bar, &mut tab, &state, Some((2, 5)))
    });
    assert!(!outcome.repaint, "already at 100%");

    // Without progress the controls shift right; "Вписать" fits the viewport.
    let plain_bar = Rect::from_min_size(pos2(0.0, 872.0), vec2(1440.0, STATUS_BAR_HEIGHT));
    let plain_left = plain_bar.right() - STATUS_PADDING - zoom_w;
    let plain_fit_x = plain_left + zoom_w - fit_w * 0.5;
    let mut expected = Camera::default();
    expected.fit_view(
        project_bounds(&tab.project).expect("demo bounds"),
        [1440.0, 900.0],
    );
    let outcome = click_ui_with(&ctx, pos2(plain_fit_x, control_y), |ui| {
        run(ui, plain_bar, &mut tab, &state, None)
    });
    assert!(outcome.repaint);
    assert_eq!(tab.camera, expected);
    let outcome = click_ui_with(&ctx, pos2(plain_fit_x, control_y), |ui| {
        run(ui, plain_bar, &mut tab, &state, None)
    });
    assert!(!outcome.repaint, "already fitted");

    // A narrow bar with progress and an active draft hint clips text without panicking.
    tab.tool = Tool::Road;
    let mut draft_state = CanvasState::new();
    draft_state.draft = Some(DraftPath::to_cursor(
        AnchorId::from("pin-a"),
        [500.0, 300.0],
    ));
    let narrow = Rect::from_min_size(pos2(0.0, 472.0), vec2(260.0, STATUS_BAR_HEIGHT));
    let outcome = run_ui_cleared(&ctx, input(), |ui| {
        run(ui, narrow, &mut tab, &draft_state, Some((1, 3)))
    });
    assert_eq!(outcome, InputOutcome::default());
    assert_eq!(tab.tool, Tool::Road);
    assert!(draft_state.draft.is_some());
}

// ----------------------------------------------------------------------
// Task 10: inline-редактирование (правила клавиш, переходы, геометрия, headless)
// ----------------------------------------------------------------------

use crate::canvas::inline_edit::{
    INLINE_BORDER, INLINE_PADDING, InlineEditOutcome, InlineKeyAction, apply_inline_key,
    compact_title_content_width, inline_editor_id, inline_editor_inset, inline_key_action,
    inline_target_at_world, inline_target_at_world_measured, inline_text_origin, inline_text_rect,
    show_inline_editor,
};

#[test]
fn compact_inline_title_width_fits_text_without_spanning_whole_plaque() {
    let ctx = headless_ctx();
    let project = demo_project();
    let viewport = input_viewport();
    let camera = Camera::default();
    let title_target = InlineTarget::LocationTitle(LocationId::from("loc-a"));
    let max_rect = inline_text_rect(&ctx, &project, camera, viewport, &title_target)
        .expect("loc-a title rect");
    let inset = inline_editor_inset(camera.zoom);
    let max_content = max_rect.width() - 2.0 * inset;
    let compact = compact_title_content_width(
        &ctx,
        &title_target,
        "Старый перевал",
        max_content,
        camera.zoom,
    )
    .expect("compact location width");
    let measured = text::measure_text(
        &ctx,
        "Старый перевал",
        TextRole::LocationTitle.style(),
        camera.zoom,
        TextWrap::none(),
    )
    .x;
    assert!(
        compact >= measured + 9.9,
        "compact={compact}, measured={measured}"
    );
    assert!(
        compact < max_content - 20.0,
        "short title must not stretch across the whole plaque: {compact} vs {max_content}"
    );
    let long = "я".repeat(400);
    let bounded = compact_title_content_width(&ctx, &title_target, &long, max_content, camera.zoom)
        .expect("bounded width");
    assert!((bounded - max_content).abs() < 1e-4);
    let note_target = InlineTarget::NoteTitle(NoteId::from("note-2"));
    let note_compact =
        compact_title_content_width(&ctx, &note_target, "Заметка-2", 208.0, camera.zoom)
            .expect("compact note width");
    assert!(note_compact < 208.0);
    assert!(
        compact_title_content_width(
            &ctx,
            &InlineTarget::PathName(PathId::from("way-around")),
            "Соляной тракт",
            200.0,
            camera.zoom
        )
        .is_none()
    );
}

fn inline_field(tab: &AtlasTab, target: &InlineTarget) -> String {
    let value = match target {
        InlineTarget::LocationTitle(id) => tab
            .project
            .locations
            .iter()
            .find(|location| &location.id == id)
            .map(|location| location.title.clone()),
        InlineTarget::PathName(id) => tab
            .project
            .paths
            .iter()
            .find(|path| &path.id == id)
            .map(|path| path.name.clone()),
        InlineTarget::PathDuration(id) => tab
            .project
            .paths
            .iter()
            .find(|path| &path.id == id)
            .map(|path| path.duration.clone()),
        InlineTarget::NoteTitle(id) => tab
            .project
            .notes
            .iter()
            .find(|note| &note.id == id)
            .map(|note| note.title.clone()),
        InlineTarget::NoteText(id) => tab
            .project
            .notes
            .iter()
            .find(|note| &note.id == id)
            .map(|note| note.text.clone()),
    };
    value.unwrap_or_default()
}

fn key_event(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn key_release_event(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn inline_key_action_rules_for_every_target() {
    let targets = [
        InlineTarget::LocationTitle(LocationId::from("loc-a")),
        InlineTarget::PathName(PathId::from("way-curved")),
        InlineTarget::PathDuration(PathId::from("way-curved")),
        InlineTarget::NoteTitle(NoteId::from("note-1")),
        InlineTarget::NoteText(NoteId::from("note-1")),
    ];
    for target in &targets {
        let multiline = matches!(target, InlineTarget::NoteText(_));
        assert_eq!(
            inline_key_action(target, Key::Enter, false, false),
            InlineKeyAction::Commit,
            "{target:?}"
        );
        assert_eq!(
            inline_key_action(target, Key::Enter, true, false),
            if multiline {
                InlineKeyAction::InsertNewline
            } else {
                InlineKeyAction::Commit
            },
            "{target:?}"
        );
        assert_eq!(
            inline_key_action(target, Key::Escape, false, false),
            InlineKeyAction::Cancel,
            "{target:?}"
        );
        assert_eq!(
            inline_key_action(target, Key::Escape, true, false),
            InlineKeyAction::Cancel,
            "{target:?}"
        );
        // Ctrl-modified shortcuts belong to the native TextEdit.
        assert_eq!(
            inline_key_action(target, Key::Enter, false, true),
            InlineKeyAction::None,
            "{target:?}"
        );
        assert_eq!(
            inline_key_action(target, Key::Escape, false, true),
            InlineKeyAction::None,
            "{target:?}"
        );
        for key in [
            Key::A,
            Key::Backspace,
            Key::Delete,
            Key::Space,
            Key::ArrowLeft,
            Key::Tab,
        ] {
            assert_eq!(
                inline_key_action(target, key, false, false),
                InlineKeyAction::None,
                "{target:?} {key:?}"
            );
        }
    }
}

#[test]
fn inline_edit_transitions_commit_and_cancel_for_every_target() {
    let cases = [
        (
            InlineTarget::LocationTitle(LocationId::from("loc-a")),
            "Старый перевал",
            "Новое имя",
        ),
        (
            InlineTarget::PathName(PathId::from("way-curved")),
            "Соляной тракт",
            "Новый тракт",
        ),
        (
            InlineTarget::PathDuration(PathId::from("way-curved")),
            "2 дня",
            "3 дня",
        ),
        (
            InlineTarget::NoteTitle(NoteId::from("note-1")),
            "Слух из таверны",
            "Новый слух",
        ),
        (
            InlineTarget::NoteText(NoteId::from("note-1")),
            "На перевале снова видели огни.",
            "Первая строка\nВторая строка",
        ),
    ];
    for (target, original, updated) in cases {
        let mut tab = input_tab();
        assert!(
            actions::begin_inline_edit(&mut tab, target.clone()),
            "{target:?}"
        );
        let edit = tab.inline_edit.as_ref().expect("inline edit must start");
        assert_eq!(edit.target, target);
        assert_eq!(edit.original, original, "{target:?}");
        assert_eq!(edit.text, original, "{target:?}");
        assert_eq!(
            edit.is_multiline(),
            matches!(target, InlineTarget::NoteText(_)),
            "{target:?}"
        );
        assert!(tab.history.in_transaction(), "{target:?}");
        assert_eq!(inline_field(&tab, &target), original, "{target:?}");

        assert!(actions::update_inline_edit(&mut tab, updated), "{target:?}");
        assert_eq!(inline_field(&tab, &target), updated, "{target:?}");
        assert_eq!(
            tab.inline_edit.as_ref().expect("active").text,
            updated,
            "{target:?}"
        );
        assert_eq!(tab.history.undo_len(), 0, "{target:?}");
        assert!(
            !actions::update_inline_edit(&mut tab, updated),
            "{target:?}"
        );

        let outcome = apply_inline_key(&mut tab, Key::Enter, false, false);
        assert_eq!(
            outcome,
            InlineEditOutcome {
                committed: true,
                repaint: true,
                ..InlineEditOutcome::default()
            },
            "{target:?}"
        );
        assert!(tab.inline_edit.is_none(), "{target:?}");
        assert!(!tab.history.in_transaction(), "{target:?}");
        assert_eq!(tab.history.undo_len(), 1, "{target:?}");
        assert_eq!(inline_field(&tab, &target), updated, "{target:?}");
        assert!(tab.undo(), "{target:?}");
        assert_eq!(inline_field(&tab, &target), original, "{target:?}");
        assert!(tab.redo(), "{target:?}");
        assert_eq!(inline_field(&tab, &target), updated, "{target:?}");

        // Esc restores the original text and leaves no history entry.
        let mut tab = input_tab();
        assert!(actions::begin_inline_edit(&mut tab, target.clone()));
        assert!(actions::update_inline_edit(&mut tab, updated));
        assert_eq!(inline_field(&tab, &target), updated, "{target:?}");
        let outcome = apply_inline_key(&mut tab, Key::Escape, false, false);
        assert_eq!(
            outcome,
            InlineEditOutcome {
                cancelled: true,
                repaint: true,
                ..InlineEditOutcome::default()
            },
            "{target:?}"
        );
        assert!(tab.inline_edit.is_none(), "{target:?}");
        assert!(!tab.history.in_transaction(), "{target:?}");
        assert_eq!(tab.history.undo_len(), 0, "{target:?}");
        assert_eq!(inline_field(&tab, &target), original, "{target:?}");
    }
}

#[test]
fn inline_apply_key_handles_multiline_newline_and_missing_edit() {
    let mut tab = input_tab();
    assert_eq!(
        apply_inline_key(&mut tab, Key::Enter, false, false),
        InlineEditOutcome::default(),
        "no active edit is a no-op"
    );
    let note_1 = NoteId::from("note-1");
    let target = InlineTarget::NoteText(note_1);
    assert!(actions::begin_inline_edit(&mut tab, target.clone()));
    assert!(actions::update_inline_edit(&mut tab, "Первая строка"));
    let outcome = apply_inline_key(&mut tab, Key::Enter, true, false);
    assert_eq!(
        outcome,
        InlineEditOutcome {
            shown: true,
            changed: true,
            repaint: true,
            ..InlineEditOutcome::default()
        }
    );
    assert_eq!(inline_field(&tab, &target), "Первая строка\n");
    assert_eq!(
        tab.inline_edit.as_ref().expect("still editing").text,
        "Первая строка\n"
    );
    assert_eq!(tab.history.undo_len(), 0);
    let outcome = apply_inline_key(&mut tab, Key::Enter, true, false);
    assert!(outcome.changed);
    assert!(!outcome.committed);
    assert_eq!(inline_field(&tab, &target), "Первая строка\n\n");

    // Ordinary keys belong to the native TextEdit and keep the editor open.
    let outcome = apply_inline_key(&mut tab, Key::A, false, false);
    assert_eq!(
        outcome,
        InlineEditOutcome {
            shown: true,
            ..InlineEditOutcome::default()
        }
    );
    assert!(tab.inline_edit.is_some());
    let outcome = apply_inline_key(&mut tab, Key::Enter, false, false);
    assert!(outcome.committed);
    assert!(tab.inline_edit.is_none());
    assert_eq!(inline_field(&tab, &target), "Первая строка\n\n");
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(
        inline_field(&tab, &target),
        "На перевале снова видели огни."
    );

    // Shift+Enter commits single-line targets instead of inserting a newline.
    let loc_a = LocationId::from("loc-a");
    let title_target = InlineTarget::LocationTitle(loc_a);
    assert!(actions::begin_inline_edit(&mut tab, title_target.clone()));
    assert!(actions::update_inline_edit(&mut tab, "Новое имя"));
    let outcome = apply_inline_key(&mut tab, Key::Enter, true, false);
    assert!(outcome.committed);
    assert!(tab.inline_edit.is_none());
    assert_eq!(inline_field(&tab, &title_target), "Новое имя");
    assert_eq!(tab.history.undo_len(), 1);

    // Ctrl+Enter is left to the TextEdit and does not commit.
    let note_title = InlineTarget::NoteTitle(NoteId::from("note-2"));
    assert!(actions::begin_inline_edit(&mut tab, note_title.clone()));
    assert!(actions::update_inline_edit(&mut tab, "Заголовок"));
    let outcome = apply_inline_key(&mut tab, Key::Enter, false, true);
    assert_eq!(
        outcome,
        InlineEditOutcome {
            shown: true,
            ..InlineEditOutcome::default()
        }
    );
    assert!(tab.inline_edit.is_some());
    let outcome = apply_inline_key(&mut tab, Key::Escape, false, false);
    assert!(outcome.cancelled);
    assert!(tab.inline_edit.is_none());
    assert_eq!(inline_field(&tab, &note_title), "Тайна обсерватории");

    // Committing without changes clears the editor but records no history.
    let mut tab = input_tab();
    assert!(actions::begin_inline_edit(&mut tab, title_target));
    let outcome = apply_inline_key(&mut tab, Key::Enter, false, false);
    assert_eq!(
        outcome,
        InlineEditOutcome {
            committed: true,
            repaint: true,
            ..InlineEditOutcome::default()
        }
    );
    assert!(tab.inline_edit.is_none());
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn inline_target_at_world_maps_plaques_notes_and_path_labels() {
    let project = demo_project();
    let labels = layout_path_labels(&project);
    let loc_a = LocationId::from("loc-a");
    let note_2 = NoteId::from("note-2");
    let way_around = PathId::from("way-around");

    // The plaque title of loc-a sits below the image at y = 211..231.
    assert_eq!(
        inline_target_at_world(&project, [100.0, 220.0], &labels),
        Some(InlineTarget::LocationTitle(loc_a))
    );
    assert_eq!(
        inline_target_at_world(&project, [150.0, 180.0], &labels),
        None,
        "the image itself does not start title editing"
    );

    // Note-2 title (y = 371..393.6) and body (y = 395.6..477).
    assert_eq!(
        inline_target_at_world(&project, [500.0, 350.0], &labels),
        Some(InlineTarget::NoteTitle(note_2.clone()))
    );
    assert_eq!(
        inline_target_at_world(&project, [500.0, 430.0], &labels),
        Some(InlineTarget::NoteText(note_2))
    );
    assert_eq!(
        inline_target_at_world(&project, [425.0, 335.0], &labels),
        None,
        "note padding is not an editable field"
    );

    // Path label: the name field is on the left, the duration field on the right.
    let label = labels
        .iter()
        .find(|label| label.path_id == way_around)
        .expect("label for way-around");
    let middle_y = label.rect.center()[1];
    assert_eq!(
        inline_target_at_world(&project, [label.rect.x + 38.0, middle_y], &labels),
        Some(InlineTarget::PathName(way_around.clone()))
    );
    assert_eq!(
        inline_target_at_world(&project, [label.rect.right() - 20.0, middle_y], &labels),
        Some(InlineTarget::PathDuration(way_around.clone()))
    );

    // Path lines, anchors and empty canvas never start inline editing.
    let line_point = path_geometry(
        &project,
        project
            .paths
            .iter()
            .find(|path| path.id == way_around)
            .expect("way-around"),
    )
    .expect("path geometry")
    .point_at(0.05);
    assert_eq!(inline_target_at_world(&project, line_point, &labels), None);
    assert_eq!(
        inline_target_at_world(&project, [60.0, 40.0], &labels),
        None
    );
    assert_eq!(
        inline_target_at_world(&project, [1300.0, 700.0], &labels),
        None
    );
}

#[test]
fn inline_text_rect_tracks_target_geometry_and_zoom() {
    let ctx = headless_ctx();
    let project = demo_project();
    let viewport = input_viewport();
    let loc_a = LocationId::from("loc-a");
    let note_2 = NoteId::from("note-2");
    let way_around = PathId::from("way-around");
    let note = project.notes[1].clone();
    let path = project
        .paths
        .iter()
        .find(|path| path.id == way_around)
        .expect("way-around")
        .clone();

    // Inset contract: border + rounded padding, independent of the target.
    assert_eq!(INLINE_BORDER, 1.0);
    assert_eq!(INLINE_PADDING, 3.0);
    assert_eq!(inline_editor_inset(1.0), 4.0);
    assert_eq!(inline_editor_inset(2.0), 8.0);
    assert_close(inline_editor_inset(2.2), 9.2, 1e-5);
    assert_eq!(inline_editor_inset(0.0), 1.0);

    let labels = layout_canvas_labels(&ctx, &project);
    let label = labels
        .iter()
        .find(|label| label.path_id == way_around)
        .expect("measured label for way-around");
    let (name_width, duration_width) = crate::canvas::layout::label_part_widths(&ctx, &path);

    for zoom in [1.0_f32, 2.2] {
        let camera = Camera::new(0.0, 0.0, zoom);
        let inset = inline_editor_inset(zoom);

        // LocationTitle: origin = title_pos of the plaque; size = field + 2 * inset.
        let title_target = InlineTarget::LocationTitle(loc_a.clone());
        let origin = inline_text_origin(&ctx, &project, camera, viewport, &title_target)
            .expect("location title origin");
        let rect = inline_text_rect(&ctx, &project, camera, viewport, &title_target)
            .expect("location title rect");
        assert_close(origin.x, 14.0 * zoom, 1e-3);
        assert_close(origin.y, 211.0 * zoom, 1e-3);
        assert_close(rect.min.x + inset, origin.x, 1e-3);
        assert_close(rect.min.y + inset, origin.y, 1e-3);
        assert_close(rect.width(), (300.0 - 24.0) * zoom + 2.0 * inset, 1e-3);
        let title_height = TextRole::LocationTitle.style().line_height_px(zoom);
        assert_close(rect.height(), title_height + 2.0 * inset, 1e-3);

        // NoteTitle: origin = title_pos of the note card; size = text field + 2 * inset.
        let card = Rect::from_min_size(
            pos2(note.x * zoom, note.y * zoom),
            vec2(
                crate::geometry::NOTE_WIDTH * zoom,
                crate::canvas::layout::note_total_height(&ctx, &note, zoom),
            ),
        );
        let note_title_target = InlineTarget::NoteTitle(note_2.clone());
        let origin = inline_text_origin(&ctx, &project, camera, viewport, &note_title_target)
            .expect("note title origin");
        let rect = inline_text_rect(&ctx, &project, camera, viewport, &note_title_target)
            .expect("note title rect");
        let expected_origin = crate::canvas::layout::note_title_screen_pos(card, zoom);
        assert_close(origin.x, expected_origin.x, 1e-3);
        assert_close(origin.y, expected_origin.y, 1e-3);
        assert_close(rect.min.x + inset, origin.x, 1e-3);
        assert_close(rect.min.y + inset, origin.y, 1e-3);
        assert_close(rect.width(), 208.0 * zoom + 2.0 * inset, 1e-3);
        let note_title_height = crate::canvas::layout::note_title_box_height() * zoom;
        assert_close(rect.height(), note_title_height + 2.0 * inset, 1e-3);

        // NoteText: origin = body_pos of the note card; height covers the body box.
        let note_text_target = InlineTarget::NoteText(note_2.clone());
        let origin = inline_text_origin(&ctx, &project, camera, viewport, &note_text_target)
            .expect("note text origin");
        let rect = inline_text_rect(&ctx, &project, camera, viewport, &note_text_target)
            .expect("note text rect");
        let expected_origin = crate::canvas::layout::note_body_screen_pos(card, zoom);
        assert_close(origin.x, expected_origin.x, 1e-3);
        assert_close(origin.y, expected_origin.y, 1e-3);
        assert_close(rect.min.x + inset, origin.x, 1e-3);
        assert_close(rect.min.y + inset, origin.y, 1e-3);
        assert_close(rect.width(), 208.0 * zoom + 2.0 * inset, 1e-3);
        let body_box = crate::canvas::layout::note_body_box_height(&ctx, &note, zoom);
        let expected_height =
            body_box - 2.0 * crate::canvas::layout::NOTE_BODY_PAD_Y * zoom + 2.0 * inset;
        assert_close(rect.height(), expected_height, 1e-3);
        assert!(rect.bottom() <= card.bottom() + inset + 1e-3);

        // PathName / PathDuration: origins = name_pos / duration_pos of the drawn label.
        let center = pos2(label.center[0] * zoom, label.center[1] * zoom);
        let label_rect =
            Rect::from_center_size(center, vec2(label.size[0] * zoom, label.size[1] * zoom));
        let name_target = InlineTarget::PathName(way_around.clone());
        let name_origin = inline_text_origin(&ctx, &project, camera, viewport, &name_target)
            .expect("path name origin");
        let name_rect = inline_text_rect(&ctx, &project, camera, viewport, &name_target)
            .expect("path name rect");
        let name_field = (name_width - 14.0).max(8.0);
        let name_galley = layout_text(
            &ctx,
            &path.name,
            TextRole::PathName.style(),
            zoom,
            Color32::WHITE,
            TextWrap {
                max_width: name_field,
                max_lines: Some(1),
                break_anywhere: true,
            },
        );
        let name_height = name_galley.size().y;
        let expected_name =
            crate::canvas::layout::path_label_name_pos(center, zoom, label.size, name_height);
        assert_close(name_origin.x, expected_name.x, 1e-3);
        assert_close(name_origin.y, expected_name.y, 1e-3);
        assert_close(name_rect.min.x + inset, name_origin.x, 1e-3);
        assert_close(name_rect.min.y + inset, name_origin.y, 1e-3);
        assert_close(name_rect.width(), name_field * zoom + 2.0 * inset, 1e-3);
        assert_close(
            name_rect.height(),
            TextRole::PathName.style().line_height_px(zoom) + 2.0 * inset,
            1e-3,
        );

        let duration_target = InlineTarget::PathDuration(way_around.clone());
        let duration_origin =
            inline_text_origin(&ctx, &project, camera, viewport, &duration_target)
                .expect("path duration origin");
        let duration_rect = inline_text_rect(&ctx, &project, camera, viewport, &duration_target)
            .expect("path duration rect");
        let duration_field = (duration_width - 14.0).max(8.0);
        let duration_galley = layout_text(
            &ctx,
            &path.duration,
            TextRole::PathDuration.style(),
            zoom,
            Color32::WHITE,
            TextWrap {
                max_width: duration_field,
                max_lines: Some(1),
                break_anywhere: true,
            },
        );
        let duration_height = duration_galley.size().y;
        let expected_duration = crate::canvas::layout::path_label_duration_pos(
            center,
            zoom,
            label.size,
            name_width,
            duration_height,
        );
        assert_close(duration_origin.x, expected_duration.x, 1e-3);
        assert_close(duration_origin.y, expected_duration.y, 1e-3);
        assert_close(duration_rect.min.x + inset, duration_origin.x, 1e-3);
        assert_close(duration_rect.min.y + inset, duration_origin.y, 1e-3);
        assert_close(
            duration_rect.width(),
            duration_field * zoom + 2.0 * inset,
            1e-3,
        );
        assert_close(
            duration_rect.height(),
            TextRole::PathDuration.style().line_height_px(zoom) + 2.0 * inset,
            1e-3,
        );
        assert!(duration_origin.x > name_origin.x + 20.0 * zoom);
        assert!(name_origin.x >= label_rect.left() + 28.0 * zoom - 1e-3);
        assert!(duration_origin.x <= label_rect.right() - 1e-3);
        assert_close(name_origin.y, center.y - name_height * 0.5, 1e-3);
        assert_close(duration_origin.y, center.y - duration_height * 0.5, 1e-3);
    }

    // Camera pan and viewport offset move origin and rect by the same screen delta.
    let camera = Camera::default();
    let title_target = InlineTarget::LocationTitle(loc_a);
    let base_origin =
        inline_text_origin(&ctx, &project, camera, viewport, &title_target).expect("base origin");
    let base_rect =
        inline_text_rect(&ctx, &project, camera, viewport, &title_target).expect("base rect");
    let shifted_camera = Camera::new(100.0, 50.0, 1.0);
    let shifted_origin =
        inline_text_origin(&ctx, &project, shifted_camera, viewport, &title_target)
            .expect("shifted origin");
    let shifted_rect = inline_text_rect(&ctx, &project, shifted_camera, viewport, &title_target)
        .expect("shifted rect");
    assert_close(shifted_origin.x, base_origin.x + 100.0, 1e-3);
    assert_close(shifted_origin.y, base_origin.y + 50.0, 1e-3);
    assert_close(shifted_rect.min.x, base_rect.min.x + 100.0, 1e-3);
    assert_close(shifted_rect.min.y, base_rect.min.y + 50.0, 1e-3);
    let offset_viewport = Rect::from_min_size(pos2(20.0, 30.0), vec2(1200.0, 800.0));
    let moved_origin = inline_text_origin(&ctx, &project, camera, offset_viewport, &title_target)
        .expect("offset viewport origin");
    let moved_rect = inline_text_rect(&ctx, &project, camera, offset_viewport, &title_target)
        .expect("offset viewport rect");
    assert_close(moved_origin.x, base_origin.x + 20.0, 1e-3);
    assert_close(moved_origin.y, base_origin.y + 30.0, 1e-3);
    assert_close(moved_rect.min.x, base_rect.min.x + 20.0, 1e-3);
    assert_close(moved_rect.min.y, base_rect.min.y + 30.0, 1e-3);

    // Missing objects have neither an origin nor an editor rect.
    for target in [
        InlineTarget::LocationTitle(LocationId::from("loc-missing")),
        InlineTarget::PathName(PathId::from("way-missing")),
        InlineTarget::PathDuration(PathId::from("way-missing")),
        InlineTarget::NoteTitle(NoteId::from("note-missing")),
        InlineTarget::NoteText(NoteId::from("note-missing")),
    ] {
        assert!(
            inline_text_origin(&ctx, &project, camera, viewport, &target).is_none(),
            "{target:?}"
        );
        assert!(
            inline_text_rect(&ctx, &project, camera, viewport, &target).is_none(),
            "{target:?}"
        );
    }
}
#[test]
fn inline_editor_id_is_stable_and_target_specific() {
    let loc_a = LocationId::from("loc-a");
    let title = InlineTarget::LocationTitle(loc_a.clone());
    assert_eq!(
        inline_editor_id(&title),
        inline_editor_id(&InlineTarget::LocationTitle(loc_a))
    );
    assert_ne!(
        inline_editor_id(&title),
        inline_editor_id(&InlineTarget::LocationTitle(LocationId::from("loc-b")))
    );
    assert_ne!(
        inline_editor_id(&title),
        inline_editor_id(&InlineTarget::NoteTitle(NoteId::from("note-1")))
    );
}

#[test]
fn show_inline_editor_headless_commits_on_enter_cancels_on_escape_and_blurs() {
    let ctx = headless_ctx();
    let viewport = input_viewport();
    let mut tab = input_tab();
    let outcome = run_ui_cleared(&ctx, input(), |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert_eq!(outcome, InlineEditOutcome::default());

    // Enter commits the edited title and records one history entry.
    let loc_a = LocationId::from("loc-a");
    let title_target = InlineTarget::LocationTitle(loc_a);
    assert!(actions::begin_inline_edit(&mut tab, title_target.clone()));
    assert!(actions::update_inline_edit(&mut tab, "Новое имя"));
    let enter = RawInput {
        events: vec![key_event(Key::Enter, Modifiers::NONE)],
        ..input()
    };
    let outcome = run_ui_cleared(&ctx, enter, |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert_eq!(
        outcome,
        InlineEditOutcome {
            committed: true,
            repaint: true,
            ..InlineEditOutcome::default()
        }
    );
    assert!(tab.inline_edit.is_none());
    assert_eq!(inline_field(&tab, &title_target), "Новое имя");
    assert_eq!(tab.history.undo_len(), 1);

    // Escape cancels and restores the original title without history.
    let note_2 = NoteId::from("note-2");
    let note_target = InlineTarget::NoteTitle(note_2.clone());
    assert!(actions::begin_inline_edit(&mut tab, note_target.clone()));
    assert!(actions::update_inline_edit(&mut tab, "Черновик"));
    let escape = RawInput {
        events: vec![key_event(Key::Escape, Modifiers::NONE)],
        ..input()
    };
    let outcome = run_ui_cleared(&ctx, escape, |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert_eq!(
        outcome,
        InlineEditOutcome {
            cancelled: true,
            repaint: true,
            ..InlineEditOutcome::default()
        }
    );
    assert!(tab.inline_edit.is_none());
    assert_eq!(inline_field(&tab, &note_target), "Тайна обсерватории");
    assert_eq!(tab.history.undo_len(), 1);

    // Blur (focus lost) commits the edit.
    let path_target = InlineTarget::PathName(PathId::from("way-curved"));
    assert!(actions::begin_inline_edit(&mut tab, path_target.clone()));
    assert!(actions::update_inline_edit(&mut tab, "Новый тракт"));
    let first = run_ui_cleared(&ctx, input(), |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert!(first.shown);
    assert!(first.repaint);
    assert!(!first.committed);
    assert!(tab.inline_edit.is_some());
    let second = run_ui_cleared(&ctx, input(), |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert!(second.shown);
    assert!(
        !second.committed,
        "a focused editor must not commit on the next frame"
    );
    assert!(tab.inline_edit.is_some());
    ctx.memory_mut(|memory| {
        memory.surrender_focus(inline_editor_id(&path_target));
    });
    let outcome = run_ui_cleared(&ctx, input(), |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert!(outcome.committed, "blur must commit: {outcome:?}");
    assert!(!outcome.shown);
    assert!(outcome.repaint);
    assert!(tab.inline_edit.is_none());
    assert_eq!(inline_field(&tab, &path_target), "Новый тракт");
    assert_eq!(tab.history.undo_len(), 2);

    // An object that disappeared while editing cancels and restores the snapshot.
    let note_target = InlineTarget::NoteTitle(note_2.clone());
    assert!(actions::begin_inline_edit(&mut tab, note_target));
    tab.project.notes.retain(|note| note.id != note_2);
    let outcome = run_ui_cleared(&ctx, input(), |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert!(outcome.cancelled);
    assert!(outcome.repaint);
    assert!(!outcome.shown);
    assert!(tab.inline_edit.is_none());
    assert!(
        tab.project.notes.iter().any(|note| note.id == note_2),
        "cancel restores the snapshot"
    );
}

#[test]
fn show_inline_editor_headless_accepts_cyrillic_typing_in_multiline_note() {
    let ctx = headless_ctx();
    let viewport = input_viewport();
    let mut tab = input_tab();
    let note_1 = NoteId::from("note-1");
    let body_target = InlineTarget::NoteText(note_1);
    assert!(actions::begin_inline_edit(&mut tab, body_target.clone()));
    let first = run_ui_cleared(&ctx, input(), |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert!(first.shown);
    assert!(first.repaint);

    // The first frame selects all text, so typing replaces the original body.
    let typed = RawInput {
        events: vec![Event::Text("Новая строка заметки".to_owned())],
        ..input()
    };
    let second = run_ui_cleared(&ctx, typed, |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert!(second.shown);
    assert!(second.changed, "typing must update the note: {second:?}");
    assert!(second.repaint);
    assert!(!second.committed);
    assert_eq!(inline_field(&tab, &body_target), "Новая строка заметки");
    assert_eq!(tab.history.undo_len(), 0);
    assert!(tab.inline_edit.is_some());

    // The cursor stays at the end of the inserted text.
    let more = RawInput {
        events: vec![Event::Text("!".to_owned())],
        ..input()
    };
    let third = run_ui_cleared(&ctx, more, |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert!(third.changed, "cursor must stay at the end: {third:?}");
    assert_eq!(inline_field(&tab, &body_target), "Новая строка заметки!");

    let enter = RawInput {
        events: vec![key_event(Key::Enter, Modifiers::NONE)],
        ..input()
    };
    let fourth = run_ui_cleared(&ctx, enter, |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert!(fourth.committed);
    assert!(tab.inline_edit.is_none());
    assert_eq!(inline_field(&tab, &body_target), "Новая строка заметки!");
    assert_eq!(tab.history.undo_len(), 1);
    assert!(tab.undo());
    assert_eq!(
        inline_field(&tab, &body_target),
        "На перевале снова видели огни."
    );
}

#[test]
fn show_inline_editor_headless_renders_every_target_at_extreme_zoom() {
    let ctx = headless_ctx();
    let viewport = input_viewport();
    let targets = [
        InlineTarget::LocationTitle(LocationId::from("loc-a")),
        InlineTarget::PathName(PathId::from("way-curved")),
        InlineTarget::PathDuration(PathId::from("way-curved")),
        InlineTarget::NoteTitle(NoteId::from("note-1")),
        InlineTarget::NoteText(NoteId::from("note-1")),
    ];
    for zoom in [MIN_ZOOM, MAX_ZOOM] {
        for target in &targets {
            let mut tab = input_tab();
            tab.camera = Camera::new(40.0, 30.0, zoom);
            assert!(
                actions::begin_inline_edit(&mut tab, target.clone()),
                "{target:?} at {zoom}"
            );
            let outcome = run_ui_cleared(&ctx, input(), |ui| {
                show_inline_editor(ui.ctx(), viewport, &mut tab)
            });
            assert!(outcome.shown, "{target:?} at {zoom}: {outcome:?}");
            assert!(outcome.repaint, "{target:?} at {zoom}");
            assert!(tab.inline_edit.is_some(), "{target:?} at {zoom}");
            let enter = RawInput {
                events: vec![key_event(Key::Enter, Modifiers::NONE)],
                ..input()
            };
            let outcome = run_ui_cleared(&ctx, enter, |ui| {
                show_inline_editor(ui.ctx(), viewport, &mut tab)
            });
            assert!(outcome.committed, "{target:?} at {zoom}: {outcome:?}");
            assert!(tab.inline_edit.is_none(), "{target:?} at {zoom}");
            // Release Enter so the next target/zoom gets repeat = false again.
            let enter_release = RawInput {
                events: vec![key_release_event(Key::Enter)],
                ..input()
            };
            run_ui_cleared(&ctx, enter_release, |_ui| {});
        }
    }
}

// ----------------------------------------------------------------------
// Task 10: headless-отрисовка контекстного меню и подтверждения удаления
// ----------------------------------------------------------------------

use crate::canvas::context_menu::show_context_menu;
use crate::canvas::input::{
    request_delete_anchor, request_delete_location, show_delete_confirmation,
};

fn pointer_press_events(pointer: Pos2) -> Vec<Event> {
    vec![
        Event::PointerMoved(pointer),
        Event::PointerButton {
            pos: pointer,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
    ]
}

fn pointer_release_event(pointer: Pos2) -> Event {
    Event::PointerButton {
        pos: pointer,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn show_context_menu_headless_renders_clamps_and_closes_on_events() {
    let ctx = headless_ctx();
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let viewport = input_viewport();
    let open_menu = |tab: &AtlasTab, state: &mut CanvasState, screen_pos: Pos2| {
        let model = context_menu_for(
            &tab.project,
            &ContextTarget::Canvas {
                world: [50.0, 60.0],
            },
            &tab.selection,
        );
        state.context_menu = Some(ContextMenuState::open(model, screen_pos));
    };
    let frame = |raw: RawInput, tab: &mut AtlasTab, state: &mut CanvasState| {
        run_ui_cleared(&ctx, raw, |ui| {
            show_context_menu(ui.ctx(), tab, state, viewport)
        })
    };

    // Without an open menu the call is a no-op.
    let outcome = frame(input(), &mut tab, &mut state);
    assert_eq!(outcome, InputOutcome::default());
    assert!(state.context_menu.is_none());

    // First frame renders the menu, clamps its position and stores its rect/bounds.
    open_menu(&tab, &mut state, pos2(100.0, 120.0));
    let outcome = frame(input(), &mut tab, &mut state);
    assert_eq!(outcome, InputOutcome::default());
    let menu = state.context_menu.clone().expect("menu must stay open");
    assert!(!menu.fresh, "the fresh flag is consumed by the first frame");
    assert_eq!(
        menu.bounds,
        Some(Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0)))
    );
    let rect = menu.rect.expect("menu rect after rendering");
    assert_close(rect.left(), 102.0, 2.0);
    assert_close(rect.top(), 122.0, 2.0);
    assert!(
        (CONTEXT_MENU_WIDTH - 1.0..=CONTEXT_MENU_WIDTH + 4.0).contains(&rect.width()),
        "unexpected menu width {}",
        rect.width()
    );
    assert!(rect.right() <= 1440.0 - 4.0);
    assert!(rect.bottom() <= 900.0 - 4.0);

    // A second plain frame keeps the menu open and stable.
    let outcome = frame(input(), &mut tab, &mut state);
    assert_eq!(outcome, InputOutcome::default());
    let again = state.context_menu.clone().expect("menu stays open");
    assert_eq!(again.rect, Some(rect));
    assert_eq!(tab.history.undo_len(), 0);

    // Esc closes the menu.
    let raw = RawInput {
        events: vec![key_event(Key::Escape, Modifiers::NONE)],
        ..input()
    };
    let outcome = frame(raw, &mut tab, &mut state);
    assert!(outcome.repaint);
    assert!(state.context_menu.is_none());

    // Tab closes the menu too.
    open_menu(&tab, &mut state, pos2(100.0, 120.0));
    frame(input(), &mut tab, &mut state);
    let raw = RawInput {
        events: vec![key_event(Key::Tab, Modifiers::NONE)],
        ..input()
    };
    let outcome = frame(raw, &mut tab, &mut state);
    assert!(outcome.repaint);
    assert!(state.context_menu.is_none());

    // Enter is not handled by the rendering function: keyboard activation belongs
    // to handle_canvas_input.
    open_menu(&tab, &mut state, pos2(100.0, 120.0));
    frame(input(), &mut tab, &mut state);
    let raw = RawInput {
        events: vec![key_event(Key::Enter, Modifiers::NONE)],
        ..input()
    };
    let outcome = frame(raw, &mut tab, &mut state);
    assert_eq!(outcome, InputOutcome::default());
    assert!(state.context_menu.is_some());
    assert_eq!(tab.project.notes.len(), 2);

    // The mouse wheel closes the menu.
    let raw = RawInput {
        events: vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, 12.0),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        }],
        ..input()
    };
    let outcome = frame(raw, &mut tab, &mut state);
    assert!(outcome.repaint);
    assert!(state.context_menu.is_none());

    // Losing window focus closes the menu.
    open_menu(&tab, &mut state, pos2(100.0, 120.0));
    frame(input(), &mut tab, &mut state);
    let raw = RawInput {
        events: vec![Event::WindowFocused(false)],
        ..input()
    };
    let outcome = frame(raw, &mut tab, &mut state);
    assert!(outcome.repaint);
    assert!(state.context_menu.is_none());

    // Changing the window size closes the menu on the next frame.
    open_menu(&tab, &mut state, pos2(100.0, 120.0));
    frame(input(), &mut tab, &mut state);
    let resized = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
        ..input()
    };
    let outcome = frame(resized, &mut tab, &mut state);
    assert!(outcome.repaint);
    assert!(state.context_menu.is_none());
    // Restore the 1440x900 viewport for the remaining frames.
    frame(input(), &mut tab, &mut state);

    // A press on the fresh frame is ignored (the right-click release cannot close it).
    open_menu(&tab, &mut state, pos2(100.0, 120.0));
    let raw = RawInput {
        events: pointer_press_events(pos2(1200.0, 800.0)),
        ..input()
    };
    let outcome = frame(raw, &mut tab, &mut state);
    assert_eq!(outcome, InputOutcome::default());
    assert!(
        state.context_menu.is_some(),
        "fresh frame ignores outside press"
    );
    let raw = RawInput {
        events: vec![pointer_release_event(pos2(1200.0, 800.0))],
        ..input()
    };
    frame(raw, &mut tab, &mut state);

    // A later click outside closes the menu.
    open_menu(&tab, &mut state, pos2(100.0, 120.0));
    frame(input(), &mut tab, &mut state);
    assert!(state.context_menu.is_some());
    let raw = RawInput {
        events: pointer_press_events(pos2(1200.0, 800.0)),
        ..input()
    };
    let outcome = frame(raw, &mut tab, &mut state);
    assert!(outcome.repaint);
    assert!(state.context_menu.is_none());
    let raw = RawInput {
        events: vec![pointer_release_event(pos2(1200.0, 800.0))],
        ..input()
    };
    frame(raw, &mut tab, &mut state);

    // A click inside the menu header does not close it.
    open_menu(&tab, &mut state, pos2(100.0, 120.0));
    frame(input(), &mut tab, &mut state);
    let header_point = pos2(160.0, 140.0);
    let raw = RawInput {
        events: pointer_press_events(header_point),
        ..input()
    };
    frame(raw, &mut tab, &mut state);
    assert!(state.context_menu.is_some());
    let raw = RawInput {
        events: vec![pointer_release_event(header_point)],
        ..input()
    };
    frame(raw, &mut tab, &mut state);
    assert!(
        state.context_menu.is_some(),
        "clicking the header must not close the menu"
    );

    // A click on an item executes its command and closes the menu.
    let menu_rect = state
        .context_menu
        .as_ref()
        .and_then(|menu| menu.rect)
        .expect("rect");
    let add_image_point = pos2(
        menu_rect.left() + 120.0,
        menu_rect.top()
            + 1.0
            + CONTEXT_MENU_PADDING
            + CONTEXT_HEADER_HEIGHT
            + CONTEXT_ITEM_HEIGHT * 1.5,
    );
    let raw = RawInput {
        events: pointer_press_events(add_image_point),
        ..input()
    };
    frame(raw, &mut tab, &mut state);
    assert!(
        state.context_menu.is_some(),
        "press alone does not activate an item"
    );
    let raw = RawInput {
        events: vec![pointer_release_event(add_image_point)],
        ..input()
    };
    let outcome = frame(raw, &mut tab, &mut state);
    assert!(
        outcome.add_image_requested,
        "clicking «Добавить изображение» must report the intent"
    );
    assert!(outcome.repaint);
    assert!(state.context_menu.is_none());
    assert_eq!(tab.history.undo_len(), 0);

    // Near the window edge the rendered menu is pulled back inside the viewport.
    open_menu(&tab, &mut state, pos2(1430.0, 890.0));
    frame(input(), &mut tab, &mut state);
    let rect = state
        .context_menu
        .as_ref()
        .and_then(|menu| menu.rect)
        .expect("clamped menu rect");
    assert!(rect.left() >= 8.0);
    assert!(rect.top() >= 8.0);
    assert!(
        rect.right() <= 1440.0 - 8.0 + 3.0,
        "menu right edge {} exceeds the viewport margin",
        rect.right()
    );
    assert!(
        rect.bottom() <= 900.0 - 8.0 + 3.0,
        "menu bottom edge {} exceeds the viewport margin",
        rect.bottom()
    );
}

#[test]
fn show_delete_confirmation_headless_handles_escape_and_enter() {
    let ctx = headless_ctx();
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let loc_a = LocationId::from("loc-a");
    let pin_c = AnchorId::from("pin-c");

    let outcome = run_ui_cleared(&ctx, input(), |ui| {
        show_delete_confirmation(ui.ctx(), &mut tab, &mut state)
    });
    assert_eq!(outcome, InputOutcome::default());

    // Render the confirmation modal without a panic; nothing is deleted yet.
    let outcome = request_delete_location(&mut tab, &mut state, &loc_a);
    assert!(outcome.repaint);
    assert!(state.pending_delete.is_some());
    let outcome = run_ui_cleared(&ctx, input(), |ui| {
        show_delete_confirmation(ui.ctx(), &mut tab, &mut state)
    });
    assert_eq!(outcome, InputOutcome::default());
    assert!(state.pending_delete.is_some());
    assert_eq!(tab.project.locations.len(), 2);

    // Esc cancels the modal.
    let escape = RawInput {
        events: vec![key_event(Key::Escape, Modifiers::NONE)],
        ..input()
    };
    let outcome = run_ui_cleared(&ctx, escape, |ui| {
        show_delete_confirmation(ui.ctx(), &mut tab, &mut state)
    });
    assert!(outcome.repaint);
    assert!(state.pending_delete.is_none());
    assert_eq!(tab.project.locations.len(), 2);
    assert_eq!(tab.history.undo_len(), 0);

    // Enter confirms the location cascade in one history entry.
    request_delete_location(&mut tab, &mut state, &loc_a);
    let enter = RawInput {
        events: vec![key_event(Key::Enter, Modifiers::NONE)],
        ..input()
    };
    let outcome = run_ui_cleared(&ctx, enter, |ui| {
        show_delete_confirmation(ui.ctx(), &mut tab, &mut state)
    });
    assert!(outcome.repaint);
    assert!(state.pending_delete.is_none());
    assert!(
        tab.project
            .locations
            .iter()
            .all(|location| location.id != loc_a)
    );
    assert_eq!(tab.history.undo_len(), 1);
    let toast = outcome.toast.expect("delete toast");
    assert_eq!(toast.message, "Локация удалена");
    assert!(tab.undo());
    assert_eq!(tab.project.locations.len(), 2);

    // Space confirms the anchor cascade as well.
    request_delete_anchor(&mut tab, &mut state, &pin_c);
    assert!(state.pending_delete.is_some());
    let space = RawInput {
        events: vec![key_event(Key::Space, Modifiers::NONE)],
        ..input()
    };
    let outcome = run_ui_cleared(&ctx, space, |ui| {
        show_delete_confirmation(ui.ctx(), &mut tab, &mut state)
    });
    assert!(outcome.repaint);
    assert!(state.pending_delete.is_none());
    assert!(
        tab.project
            .locations
            .iter()
            .all(|location| location.anchors.iter().all(|anchor| anchor.id != pin_c))
    );
    assert_eq!(tab.history.undo_len(), 1);
}

// ----------------------------------------------------------------------
// Task 10 QA-ревью: регрессии T10-QA-01, 02, 12 (кадровые цепочки egui)
// ----------------------------------------------------------------------

use crate::canvas::input::{handle_canvas_input_egui, handle_canvas_input_with_measured_labels};

fn open_menu_with_highlight(
    state: &mut CanvasState,
    model: ContextMenuModel,
    screen_pos: Pos2,
    label: &str,
) {
    let mut menu = ContextMenuState::open(model, screen_pos);
    let index = menu
        .items
        .iter()
        .position(|item| item.label == label)
        .unwrap_or_else(|| panic!("menu must contain {label:?}"));
    assert!(
        menu.items[index].is_actionable(),
        "{label} must be actionable"
    );
    menu.highlighted = Some(index);
    state.context_menu = Some(menu);
}

fn menu_item_center_y(menu: &ContextMenuState, label: &str) -> Option<f32> {
    let rect = menu.rect?;
    let mut y = rect.top() + 1.0 + CONTEXT_MENU_PADDING + CONTEXT_HEADER_HEIGHT;
    for item in &menu.items {
        let height = match item.kind {
            ContextMenuItemKind::Section => CONTEXT_SECTION_HEIGHT,
            ContextMenuItemKind::Separator => CONTEXT_SEPARATOR_HEIGHT,
            _ => CONTEXT_ITEM_HEIGHT,
        };
        if item.label == label {
            return Some(y + height * 0.5);
        }
        y += height;
    }
    None
}

#[test]
fn regression_t10_qa01_menu_delete_enter_and_space_do_not_confirm_in_same_frame() {
    let ctx = headless_ctx();
    let viewport = input_viewport();
    let loc_b = LocationId::from("loc-b");
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let model = context_menu_for(
        &tab.project,
        &ContextTarget::Location(loc_b.clone()),
        &Selection::None,
    );
    open_menu_with_highlight(&mut state, model, pos2(300.0, 200.0), "Удалить локацию");

    // Enter activates «Удалить локацию»; the dialog rendered in the same frame
    // must not consume the same key press as confirmation.
    let enter = RawInput {
        events: vec![key_event(Key::Enter, Modifiers::NONE)],
        ..input()
    };
    let (input_outcome, dialog_outcome) = run_ui_cleared(&ctx, enter, |ui| {
        let input_outcome = handle_canvas_input_egui(ui.ctx(), viewport, &mut tab, &mut state);
        let dialog_outcome = show_delete_confirmation(ui.ctx(), &mut tab, &mut state);
        (input_outcome, dialog_outcome)
    });
    assert!(input_outcome.repaint);
    assert!(state.context_menu.is_none());
    assert!(
        state.pending_delete.is_some(),
        "Enter must activate the delete menu item"
    );
    assert_eq!(
        dialog_outcome,
        InputOutcome::default(),
        "the confirmation dialog must not confirm with the activation key press"
    );
    assert!(
        tab.project
            .locations
            .iter()
            .any(|location| location.id == loc_b),
        "the project must stay untouched until confirmation"
    );
    assert_eq!(tab.history.undo_len(), 0);

    // egui reports a repeated press without a release as `repeat = true`;
    // release Enter before the separate confirmation press.
    let enter_release = RawInput {
        events: vec![key_release_event(Key::Enter)],
        ..input()
    };
    run_ui_cleared(&ctx, enter_release, |_ui| {});

    // A separate Enter press confirms the pending deletion.
    let enter = RawInput {
        events: vec![key_event(Key::Enter, Modifiers::NONE)],
        ..input()
    };
    let (_, dialog_outcome) = run_ui_cleared(&ctx, enter, |ui| {
        let input_outcome = handle_canvas_input_egui(ui.ctx(), viewport, &mut tab, &mut state);
        let dialog_outcome = show_delete_confirmation(ui.ctx(), &mut tab, &mut state);
        (input_outcome, dialog_outcome)
    });
    assert!(dialog_outcome.repaint);
    assert!(dialog_outcome.toast.is_some());
    assert!(state.pending_delete.is_none());
    assert!(
        tab.project
            .locations
            .iter()
            .all(|location| location.id != loc_b)
    );
    assert_eq!(tab.history.undo_len(), 1);

    // Space behaves the same way for the anchor cascade confirmation.
    let ctx = headless_ctx();
    let pin_c = AnchorId::from("pin-c");
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let model = context_menu_for(
        &tab.project,
        &ContextTarget::Anchor(pin_c.clone()),
        &Selection::None,
    );
    open_menu_with_highlight(&mut state, model, pos2(300.0, 200.0), "Удалить точку");
    let space = RawInput {
        events: vec![key_event(Key::Space, Modifiers::NONE)],
        ..input()
    };
    let (input_outcome, dialog_outcome) = run_ui_cleared(&ctx, space, |ui| {
        let input_outcome = handle_canvas_input_egui(ui.ctx(), viewport, &mut tab, &mut state);
        let dialog_outcome = show_delete_confirmation(ui.ctx(), &mut tab, &mut state);
        (input_outcome, dialog_outcome)
    });
    assert!(input_outcome.repaint);
    assert_eq!(dialog_outcome, InputOutcome::default());
    assert!(state.context_menu.is_none());
    assert!(state.pending_delete.is_some());
    assert!(matches!(
        state.pending_delete.as_ref().map(|pending| &pending.action),
        Some(DeleteAction::Anchor(id)) if id == &pin_c
    ));
    assert_eq!(tab.project.paths.len(), 4);
    assert_eq!(tab.history.undo_len(), 0);

    // Release Space before the separate Enter confirmation press.
    let space_release = RawInput {
        events: vec![key_release_event(Key::Space)],
        ..input()
    };
    run_ui_cleared(&ctx, space_release, |_ui| {});

    let enter = RawInput {
        events: vec![key_event(Key::Enter, Modifiers::NONE)],
        ..input()
    };
    let (_, dialog_outcome) = run_ui_cleared(&ctx, enter, |ui| {
        let input_outcome = handle_canvas_input_egui(ui.ctx(), viewport, &mut tab, &mut state);
        let dialog_outcome = show_delete_confirmation(ui.ctx(), &mut tab, &mut state);
        (input_outcome, dialog_outcome)
    });
    assert!(dialog_outcome.repaint);
    assert!(state.pending_delete.is_none());
    assert!(
        tab.project
            .paths
            .iter()
            .all(|path| path.from != pin_c && path.to != pin_c)
    );
    assert_eq!(tab.project.paths.len(), 2);
    assert_eq!(tab.history.undo_len(), 1);
}

#[test]
fn regression_t10_qa01_mouse_click_on_delete_item_does_not_confirm_in_same_frame() {
    let ctx = headless_ctx();
    let viewport = input_viewport();
    let loc_b = LocationId::from("loc-b");
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let model = context_menu_for(
        &tab.project,
        &ContextTarget::Location(loc_b.clone()),
        &Selection::None,
    );
    state.context_menu = Some(ContextMenuState::open(model, pos2(100.0, 120.0)));
    let frame = |raw: RawInput, tab: &mut AtlasTab, state: &mut CanvasState| {
        run_ui_cleared(&ctx, raw, |ui| {
            let input_outcome = handle_canvas_input_egui(ui.ctx(), viewport, tab, state);
            let menu_outcome = show_context_menu(ui.ctx(), tab, state, viewport);
            let dialog_outcome = show_delete_confirmation(ui.ctx(), tab, state);
            (input_outcome, menu_outcome, dialog_outcome)
        })
    };

    let (_, _, dialog_outcome) = frame(input(), &mut tab, &mut state);
    assert_eq!(dialog_outcome, InputOutcome::default());
    // egui 0.38 needs a sizing pass for a new Area before it becomes interactive.
    let (_, _, dialog_outcome) = frame(input(), &mut tab, &mut state);
    assert_eq!(dialog_outcome, InputOutcome::default());
    let menu = state.context_menu.clone().expect("menu must be open");
    let rect = menu.rect.expect("menu rect after rendering");
    let delete_y = menu_item_center_y(&menu, "Удалить локацию").expect("delete item");
    let point = pos2(rect.left() + 120.0, delete_y);

    let press = RawInput {
        events: pointer_press_events(point),
        ..input()
    };
    let (_, _, dialog_outcome) = frame(press, &mut tab, &mut state);
    assert_eq!(dialog_outcome, InputOutcome::default());
    assert!(
        state.context_menu.is_some(),
        "press must not activate the item"
    );
    assert!(state.pending_delete.is_none());

    let release = RawInput {
        events: vec![pointer_release_event(point)],
        ..input()
    };
    let (_, menu_outcome, dialog_outcome) = frame(release, &mut tab, &mut state);
    assert!(menu_outcome.repaint);
    assert_eq!(
        dialog_outcome,
        InputOutcome::default(),
        "a mouse click on «Удалить локацию» must not confirm the dialog in the same frame"
    );
    assert!(state.context_menu.is_none());
    assert!(state.pending_delete.is_some());
    assert!(
        tab.project
            .locations
            .iter()
            .any(|location| location.id == loc_b)
    );
    assert_eq!(tab.history.undo_len(), 0);

    let enter = RawInput {
        events: vec![key_event(Key::Enter, Modifiers::NONE)],
        ..input()
    };
    let (_, _, dialog_outcome) = frame(enter, &mut tab, &mut state);
    assert!(dialog_outcome.repaint);
    assert!(state.pending_delete.is_none());
    assert!(
        tab.project
            .locations
            .iter()
            .all(|location| location.id != loc_b)
    );
    assert_eq!(tab.history.undo_len(), 1);
}

#[test]
fn regression_t10_qa02_menu_inline_commands_keep_editor_open_after_enter() {
    let viewport = input_viewport();

    // «Переименовать» location: Enter opens the inline editor and does not commit it.
    let ctx = headless_ctx();
    let loc_a = LocationId::from("loc-a");
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let model = context_menu_for(
        &tab.project,
        &ContextTarget::Location(loc_a.clone()),
        &Selection::None,
    );
    open_menu_with_highlight(&mut state, model, pos2(300.0, 200.0), "Переименовать");
    let enter = RawInput {
        events: vec![key_event(Key::Enter, Modifiers::NONE)],
        ..input()
    };
    let (input_outcome, edit_outcome) = run_ui_cleared(&ctx, enter, |ui| {
        let input_outcome = handle_canvas_input_egui(ui.ctx(), viewport, &mut tab, &mut state);
        let edit_outcome = show_inline_editor(ui.ctx(), viewport, &mut tab);
        (input_outcome, edit_outcome)
    });
    assert!(input_outcome.repaint);
    assert!(state.context_menu.is_none());
    assert!(
        edit_outcome.shown,
        "editor must render in the activation frame"
    );
    assert!(!edit_outcome.committed);
    assert!(!edit_outcome.cancelled);
    let edit = tab.inline_edit.clone().expect("inline edit must stay open");
    assert_eq!(edit.target, InlineTarget::LocationTitle(loc_a.clone()));
    assert_eq!(edit.text, "Старый перевал");
    assert!(tab.history.in_transaction());
    let second = run_ui_cleared(&ctx, input(), |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert!(
        second.shown && !second.committed && !second.cancelled,
        "editor must remain open on the next frame: {second:?}"
    );
    assert!(tab.inline_edit.is_some());
    assert!(ctx.memory(
        |memory| memory.has_focus(inline_editor_id(&InlineTarget::LocationTitle(
            loc_a.clone()
        )))
    ));
    assert!(actions::update_inline_edit(&mut tab, "Новое имя"));
    let enter = RawInput {
        events: vec![key_event(Key::Enter, Modifiers::NONE)],
        ..input()
    };
    let outcome = run_ui_cleared(&ctx, enter, |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert!(outcome.committed);
    assert!(tab.inline_edit.is_none());
    assert_eq!(
        tab.project
            .locations
            .iter()
            .find(|location| location.id == loc_a)
            .expect("loc-a")
            .title,
        "Новое имя"
    );
    assert_eq!(tab.history.undo_len(), 1);

    // «Редактировать заголовок» note: Enter opens the editor; Esc later cancels it.
    let ctx = headless_ctx();
    let note_2 = NoteId::from("note-2");
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let model = context_menu_for(
        &tab.project,
        &ContextTarget::Note(note_2.clone()),
        &Selection::None,
    );
    open_menu_with_highlight(
        &mut state,
        model,
        pos2(300.0, 200.0),
        "Редактировать заголовок",
    );
    let enter = RawInput {
        events: vec![key_event(Key::Enter, Modifiers::NONE)],
        ..input()
    };
    let (_, edit_outcome) = run_ui_cleared(&ctx, enter, |ui| {
        let input_outcome = handle_canvas_input_egui(ui.ctx(), viewport, &mut tab, &mut state);
        let edit_outcome = show_inline_editor(ui.ctx(), viewport, &mut tab);
        (input_outcome, edit_outcome)
    });
    assert!(edit_outcome.shown);
    assert!(!edit_outcome.committed);
    let edit = tab
        .inline_edit
        .clone()
        .expect("note title editor must stay open");
    assert_eq!(edit.target, InlineTarget::NoteTitle(note_2.clone()));
    assert_eq!(edit.original, "Тайна обсерватории");
    assert!(tab.history.in_transaction());
    let second = run_ui_cleared(&ctx, input(), |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert!(
        second.shown && !second.committed,
        "note title editor must remain open: {second:?}"
    );
    assert!(tab.inline_edit.is_some());
    let escape = RawInput {
        events: vec![key_event(Key::Escape, Modifiers::NONE)],
        ..input()
    };
    let outcome = run_ui_cleared(&ctx, escape, |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert!(outcome.cancelled);
    assert!(tab.inline_edit.is_none());
    assert_eq!(
        tab.project
            .notes
            .iter()
            .find(|note| note.id == note_2)
            .expect("note-2")
            .title,
        "Тайна обсерватории"
    );

    // «Создать заметку здесь»: the new note is created and its title editor stays open.
    let ctx = headless_ctx();
    let mut tab = input_tab();
    let mut state = CanvasState::new();
    let notes_before = tab.project.notes.len();
    let model = context_menu_for(
        &tab.project,
        &ContextTarget::Canvas {
            world: [1000.0, 500.0],
        },
        &Selection::None,
    );
    open_menu_with_highlight(
        &mut state,
        model,
        pos2(1000.0, 500.0),
        "Создать заметку здесь",
    );
    let enter = RawInput {
        events: vec![key_event(Key::Enter, Modifiers::NONE)],
        ..input()
    };
    let (_, edit_outcome) = run_ui_cleared(&ctx, enter, |ui| {
        let input_outcome = handle_canvas_input_egui(ui.ctx(), viewport, &mut tab, &mut state);
        let edit_outcome = show_inline_editor(ui.ctx(), viewport, &mut tab);
        (input_outcome, edit_outcome)
    });
    assert!(edit_outcome.shown);
    assert!(!edit_outcome.committed);
    assert_eq!(tab.project.notes.len(), notes_before + 1);
    let new_note = tab.project.notes.last().expect("new note").clone();
    assert_eq!((new_note.x, new_note.y), (1000.0, 500.0));
    let edit = tab.inline_edit.clone().expect("new note title editor");
    assert_eq!(edit.target, InlineTarget::NoteTitle(new_note.id.clone()));
    assert_eq!(edit.text, "Заметка Мастера");
    assert!(tab.history.in_transaction());
    assert_eq!(tab.history.undo_len(), 1);
    let second = run_ui_cleared(&ctx, input(), |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert!(
        second.shown && !second.committed,
        "new note title editor must remain open: {second:?}"
    );
    assert!(tab.inline_edit.is_some());
    assert!(actions::update_inline_edit(&mut tab, "Заметка у тракта"));
    let enter = RawInput {
        events: vec![key_event(Key::Enter, Modifiers::NONE)],
        ..input()
    };
    let outcome = run_ui_cleared(&ctx, enter, |ui| {
        show_inline_editor(ui.ctx(), viewport, &mut tab)
    });
    assert!(outcome.committed);
    assert!(tab.inline_edit.is_none());
    assert_eq!(
        tab.project
            .notes
            .iter()
            .find(|note| note.id == new_note.id)
            .expect("new note")
            .title,
        "Заметка у тракта"
    );
    assert_eq!(tab.history.undo_len(), 2);
}

fn qa12_shifted_label_project() -> Project {
    let location = |id: &str, x: f32, anchor_id: &str, u: f32| Location {
        id: LocationId::from(id),
        title: "Локация".to_owned(),
        description: String::new(),
        image: AssetId::from("asset-shared"),
        x,
        y: 0.0,
        width: 300.0,
        aspect: 1.5,
        anchors: vec![Anchor {
            id: AnchorId::from(anchor_id),
            name: "Точка".to_owned(),
            u,
            v: 0.5,
            size: None,
        }],
        z_index: 0,
        group_id: None,
        hidden: false,
        locked: false,
    };
    Project {
        title: "Сдвинутая подпись".to_owned(),
        locations: vec![
            location("loc-a", 0.0, "pin-a", 0.9),
            location("loc-b", 700.0, "pin-b", 0.2),
        ],
        paths: vec![Path {
            id: PathId::from("way-1"),
            from: AnchorId::from("pin-a"),
            to: AnchorId::from("pin-b"),
            name: "Прямой тракт".to_owned(),
            duration: "2 дня".to_owned(),
            travel_hours: 48.0,
            kind: PathKind::Road,
            shape: PathShape::Curved,
            routing: PathRouting::Over,
            bidirectional: false,
            bend: 0.0,
            waypoints: Vec::new(),
            description: String::new(),
            z_index: DEFAULT_PATH_Z,
            hidden: false,
            locked: false,
        }],
        notes: vec![Note {
            id: NoteId::from("note-block"),
            x: 480.0,
            y: 60.0,
            width: NOTE_DEFAULT_WIDTH,
            height: None,
            tone: NoteTone::Parchment,
            title: "Заметка на пути".to_owned(),
            text: "Закрывает середину пути.".to_owned(),
            z_index: 0,
            group_id: None,
            attachment: None,
            hidden: false,
            locked: false,
        }],
        groups: Vec::new(),
    }
}

#[test]
fn regression_t10_qa12_menu_reopen_hits_measured_shifted_path_label() {
    let ctx = headless_ctx();
    let viewport = input_viewport();
    let way = PathId::from("way-1");
    let mut tab = menu_tab(qa12_shifted_label_project());
    let mut state = CanvasState::new();
    let labels = run_ui_cleared(&ctx, input(), |ui| {
        layout_canvas_labels(ui.ctx(), &tab.project)
    });
    let label = labels
        .iter()
        .find(|label| label.path_id == way)
        .expect("measured label for way-1");
    let mid = path_geometry(&tab.project, &tab.project.paths[0])
        .expect("geometry")
        .midpoint();
    let center = label.rect.center();
    let offset = ((center[0] - mid[0]).powi(2) + (center[1] - mid[1]).powi(2)).sqrt();
    assert!(
        offset > 10.0,
        "fixture must place the label away from the path midpoint, offset={offset}"
    );
    let label_pos = pos2(center[0], center[1]);
    assert!(viewport.contains(label_pos));

    // The menu is already open; a right click on the shifted label must reopen
    // the Path menu (measured labels), not the canvas menu.
    let model = context_menu_for(
        &tab.project,
        &ContextTarget::Canvas {
            world: [1200.0, 700.0],
        },
        &Selection::None,
    );
    state.context_menu = Some(ContextMenuState::open(model, pos2(1200.0, 700.0)));
    let raw = RawInput {
        events: vec![
            Event::PointerMoved(label_pos),
            Event::PointerButton {
                pos: label_pos,
                button: PointerButton::Secondary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
        ..input()
    };
    let outcome = run_ui_cleared(&ctx, raw, |ui| {
        handle_canvas_input_egui(ui.ctx(), viewport, &mut tab, &mut state)
    });
    assert!(outcome.repaint);
    assert_eq!(tab.selection, Selection::Path(way.clone()));
    let menu = state.context_menu.clone().expect("path menu after reopen");
    assert_eq!(menu.target, ContextTarget::Path(way.clone()));
    assert_eq!(menu.highlighted, Some(0));
}

// ----------------------------------------------------------------------
// Task 10 QA-ревью: регрессии T10-QA-03, 04, 11
// ----------------------------------------------------------------------

fn qa03_long_cyrillic_label_project() -> Project {
    Project {
        title: "Длинная подпись".to_owned(),
        locations: vec![Location {
            id: LocationId::from("loc-a"),
            title: "Перевал".to_owned(),
            description: String::new(),
            image: AssetId::from("asset-a"),
            x: 0.0,
            y: 0.0,
            width: 300.0,
            aspect: 1.5,
            anchors: vec![
                Anchor {
                    id: AnchorId::from("pin-a"),
                    name: "Начало".to_owned(),
                    u: 0.2,
                    v: 0.2,
                    size: None,
                },
                Anchor {
                    id: AnchorId::from("pin-b"),
                    name: "Конец".to_owned(),
                    u: 0.8,
                    v: 0.8,
                    size: None,
                },
            ],
            z_index: 0,
            group_id: None,
            hidden: false,
            locked: false,
        }],
        paths: vec![Path {
            id: PathId::from("way-long"),
            from: AnchorId::from("pin-a"),
            to: AnchorId::from("pin-b"),
            name: "Широкошумная жуть щели жмых мышь".to_owned(),
            duration: "48 часов".to_owned(),
            travel_hours: 48.0,
            kind: PathKind::Road,
            shape: PathShape::Curved,
            routing: PathRouting::Over,
            bidirectional: false,
            bend: 0.0,
            waypoints: Vec::new(),
            description: String::new(),
            z_index: DEFAULT_PATH_Z,
            hidden: false,
            locked: false,
        }],
        notes: Vec::new(),
        groups: Vec::new(),
    }
}

#[test]
fn regression_t10_qa03_measured_label_double_click_splits_name_and_duration() {
    let ctx = headless_ctx();
    let viewport = input_viewport();
    // The fixture label sits above the origin; pan the camera so the drawn label
    // (and the double-click points) are inside the viewport.
    let camera = Camera::new(0.0, 100.0, 1.0);
    let way = PathId::from("way-long");
    let project = qa03_long_cyrillic_label_project();
    let path = project.paths[0].clone();
    let measured = crate::canvas::layout::label_part_widths(&ctx, &path);
    let estimated = crate::canvas::layout::estimated_label_part_widths(&path);
    assert!(
        (measured.0 - estimated.0).abs() > 1.0,
        "fixture must distinguish measured and estimated widths: {measured:?} vs {estimated:?}"
    );
    let labels = run_ui_cleared(&ctx, input(), |ui| layout_canvas_labels(ui.ctx(), &project));
    let label = labels
        .iter()
        .find(|label| label.path_id == way)
        .expect("measured label for way-long");
    let inset = inline_editor_inset(1.0);
    let name_target = InlineTarget::PathName(way.clone());
    let duration_target = InlineTarget::PathDuration(way.clone());
    let name_rect =
        inline_text_rect(&ctx, &project, camera, viewport, &name_target).expect("name rect");
    let duration_rect = inline_text_rect(&ctx, &project, camera, viewport, &duration_target)
        .expect("duration rect");

    // Right part of the drawn duration field must classify as PathDuration.
    let duration_screen = pos2(
        duration_rect.right() - inset - 3.0,
        duration_rect.center().y,
    );
    assert!(duration_rect.contains(duration_screen));
    assert!(viewport.contains(duration_screen));
    let duration_world = camera.screen_to_world([duration_screen.x, duration_screen.y]);
    assert!(
        label.rect.contains(duration_world),
        "duration point must lie inside the drawn measured label"
    );
    assert_eq!(
        inline_target_at_world_measured(&ctx, &project, duration_world, &labels),
        Some(duration_target.clone())
    );

    // Left part of the drawn name field.
    let name_screen = pos2(name_rect.left() + inset + 5.0, name_rect.center().y);
    assert!(name_rect.contains(name_screen));
    assert!(viewport.contains(name_screen));
    let name_world = camera.screen_to_world([name_screen.x, name_screen.y]);
    assert!(label.rect.contains(name_world));
    assert_eq!(
        inline_target_at_world_measured(&ctx, &project, name_world, &labels),
        Some(name_target.clone())
    );
    // Just left of the measured duration boundary the point still belongs to the
    // name field; estimated widths would already classify it as duration.
    let boundary_world = [
        label.rect.x + 44.0 + measured.0 - 2.0,
        label.rect.center()[1],
    ];
    assert!(label.rect.contains(boundary_world));
    assert_eq!(
        inline_target_at_world_measured(&ctx, &project, boundary_world, &labels),
        Some(name_target.clone())
    );

    // Double click through the measured egui input path opens PathDuration...
    let mut tab = menu_tab(project.clone());
    tab.camera = camera;
    let mut state = CanvasState::new();
    let outcome = handle_canvas_input_with_measured_labels(
        &ctx,
        &mut tab,
        &mut state,
        viewport,
        &CanvasInput::double_click(duration_screen, SelectModifiers::NONE),
    );
    assert!(outcome.repaint);
    assert_eq!(
        tab.inline_edit.as_ref().map(|edit| edit.target.clone()),
        Some(duration_target)
    );

    // ...and the name part opens PathName.
    let mut tab = menu_tab(project);
    tab.camera = camera;
    let mut state = CanvasState::new();
    let outcome = handle_canvas_input_with_measured_labels(
        &ctx,
        &mut tab,
        &mut state,
        viewport,
        &CanvasInput::double_click(name_screen, SelectModifiers::NONE),
    );
    assert!(outcome.repaint);
    assert_eq!(
        tab.inline_edit.as_ref().map(|edit| edit.target.clone()),
        Some(name_target)
    );
}

fn qa04_many_locations_project() -> Project {
    let locations: Vec<Location> = (0..30)
        .map(|index| Location {
            id: LocationId::from(format!("loc-{index:02}")),
            title: format!("Локация {index:02}"),
            description: String::new(),
            image: AssetId::from("asset-a"),
            x: (index as f32) * 40.0,
            y: (index as f32) * 30.0,
            width: 300.0,
            aspect: 1.5,
            anchors: Vec::new(),
            z_index: 0,
            group_id: if index == 0 {
                Some(GroupId::from("grp-1"))
            } else {
                None
            },
            hidden: false,
            locked: false,
        })
        .collect();
    Project {
        title: "Много локаций".to_owned(),
        locations,
        paths: Vec::new(),
        notes: vec![Note {
            id: NoteId::from("note-1"),
            x: 50.0,
            y: 50.0,
            width: NOTE_DEFAULT_WIDTH,
            height: None,
            tone: NoteTone::Parchment,
            title: "Заметка".to_owned(),
            text: "Текст заметки.".to_owned(),
            z_index: 0,
            group_id: Some(GroupId::from("grp-1")),
            attachment: None,
            hidden: false,
            locked: false,
        }],
        groups: vec![Group {
            id: GroupId::from("grp-1"),
            name: "Группа 1".to_owned(),
            color: GroupColor::Gold,
            parent_id: None,
            hidden: false,
            locked: false,
        }],
    }
}

#[test]
fn regression_t10_qa04_long_note_menu_scrolls_and_keeps_all_items_reachable() {
    let project = qa04_many_locations_project();
    let note_id = NoteId::from("note-1");
    let model = context_menu_for(
        &project,
        &ContextTarget::Note(note_id.clone()),
        &Selection::Note(note_id.clone()),
    );
    let labels: Vec<&str> = model.items.iter().map(|item| item.label.as_str()).collect();
    for required in [
        "Прикрепить к локации",
        "Прикрепить к группе",
        "Слой",
        "Группа",
        "Удалить заметку",
    ] {
        assert!(labels.contains(&required), "missing menu item {required}");
    }
    let attach_count = model
        .items
        .iter()
        .filter(|item| {
            item.command
                .as_ref()
                .is_some_and(|command| matches!(command, ContextCommand::AttachNote { .. }))
        })
        .count();
    assert_eq!(attach_count, 30);
    let full_height = context_menu_height(&model.items);
    assert!(
        full_height > 900.0,
        "fixture must overflow the window, height={full_height}"
    );

    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0));
    let max_height = bounds.height() - 2.0 * crate::canvas::context_menu::CONTEXT_MENU_EDGE_MARGIN;
    let actionable = model.actionable_indices();
    let mut state = ContextMenuState::open(model, pos2(300.0, 100.0));
    assert_eq!(state.scroll_top, 0);
    assert_eq!(state.highlighted, Some(actionable[0]));

    // The visible window is limited by the window height and starts at the top.
    let window = menu_window(
        &state.items,
        state.highlighted,
        state.scroll_top,
        max_height,
    );
    assert_eq!(window.start, 0);
    assert!(window.end < state.items.len());
    assert_eq!(window.hidden_above, 0);
    assert!(window.hidden_below > 0);
    assert_eq!(window.indicators_height, 21.0);
    assert!(window.height() <= max_height + 1e-3);
    let pos = clamp_menu_pos(
        pos2(300.0, 100.0),
        vec2(CONTEXT_MENU_WIDTH, window.height()),
        bounds,
    );
    assert!(pos.y >= 8.0);
    assert!(pos.y + window.height() <= bounds.bottom() - 8.0 + 1e-3);

    // Keyboard walk visits every actionable item and keeps it inside the scroll window.
    let mut visited = Vec::new();
    for _ in 0..actionable.len() {
        let index = state.highlighted.expect("highlighted item");
        let window = menu_window(
            &state.items,
            state.highlighted,
            state.scroll_top,
            max_height,
        );
        assert!(
            window.height() <= max_height + 1e-3,
            "window overflows: {} > {max_height}",
            window.height()
        );
        assert!(
            (window.start..window.end).contains(&index),
            "highlight {index} outside window {}..{}",
            window.start,
            window.end
        );
        visited.push(index);
        assert_eq!(
            menu_key_action(&mut state, Key::ArrowDown),
            MenuKeyAction::MoveHighlight
        );
    }
    visited.sort_unstable();
    assert_eq!(visited, actionable);
    let attach_visited = visited
        .iter()
        .filter(|&&index| {
            state.items[index]
                .command
                .as_ref()
                .is_some_and(|command| matches!(command, ContextCommand::AttachNote { .. }))
        })
        .count();
    assert_eq!(attach_visited, 30);
    for required in ["Наверх", "Разгруппировать", "Удалить заметку"]
    {
        assert!(
            visited
                .iter()
                .any(|&index| state.items[index].label.as_str() == required),
            "actionable item {required} must be reachable by keyboard"
        );
    }

    // End/Home jump to the last/first actionable item and scroll the window with them.
    assert_eq!(
        menu_key_action(&mut state, Key::End),
        MenuKeyAction::MoveHighlight
    );
    let last = state.highlighted.expect("last highlight");
    assert_eq!(state.items[last].label, "Удалить заметку");
    let window = menu_window(
        &state.items,
        state.highlighted,
        state.scroll_top,
        max_height,
    );
    assert!(window.start > 0);
    assert_eq!(window.end, state.items.len());
    assert!((window.start..window.end).contains(&last));
    assert!(window.hidden_above > 0);
    assert_eq!(window.hidden_below, 0);
    assert!(window.height() <= max_height + 1e-3);
    assert_eq!(
        menu_key_action(&mut state, Key::Home),
        MenuKeyAction::MoveHighlight
    );
    assert_eq!(state.highlighted, Some(actionable[0]));

    // Headless render stays inside the viewport and scrolls to the highlighted end.
    let ctx = headless_ctx();
    let viewport = input_viewport();
    let mut tab = menu_tab(qa04_many_locations_project());
    let mut canvas_state = CanvasState::new();
    let model = context_menu_for(
        &tab.project,
        &ContextTarget::Note(note_id.clone()),
        &Selection::Note(note_id.clone()),
    );
    canvas_state.context_menu = Some(ContextMenuState::open(model, pos2(300.0, 100.0)));
    let outcome = run_ui_cleared(&ctx, input(), |ui| {
        show_context_menu(ui.ctx(), &mut tab, &mut canvas_state, viewport)
    });
    assert_eq!(outcome, InputOutcome::default());
    let menu = canvas_state.context_menu.clone().expect("menu");
    let rect = menu.rect.expect("menu rect");
    assert!(rect.top() >= 8.0 - 3.0);
    assert!(
        rect.bottom() <= viewport.bottom() - 8.0 + 4.0,
        "menu bottom {} exceeds the viewport",
        rect.bottom()
    );
    assert!(rect.height() <= max_height + 4.0);
    assert_eq!(menu.scroll_top, 0);

    canvas_state
        .context_menu
        .as_mut()
        .expect("menu")
        .highlight_last();
    let outcome = run_ui_cleared(&ctx, input(), |ui| {
        show_context_menu(ui.ctx(), &mut tab, &mut canvas_state, viewport)
    });
    assert_eq!(outcome, InputOutcome::default());
    let menu = canvas_state
        .context_menu
        .clone()
        .expect("menu after scroll");
    let rect = menu.rect.expect("menu rect after scroll");
    assert!(
        menu.scroll_top > 0,
        "highlighting the last item must scroll the window"
    );
    assert!(rect.top() >= 8.0 - 3.0);
    assert!(rect.bottom() <= viewport.bottom() - 8.0 + 4.0);
    assert!(rect.height() <= max_height + 4.0);
}

#[test]
fn regression_t10_qa11_inline_origin_matches_drawn_text_positions() {
    let ctx = headless_ctx();
    let project = demo_project();
    let viewport = input_viewport();
    let note = project.notes[1].clone();
    let location = project.locations[0].clone();
    for zoom in [1.0_f32, 2.2] {
        let camera = Camera::new(0.0, 0.0, zoom);
        let inset = inline_editor_inset(zoom);
        assert_close(
            inset,
            INLINE_BORDER * zoom + (INLINE_PADDING * zoom).round().clamp(1.0, 12.0),
            1e-6,
        );
        let card = Rect::from_min_size(
            pos2(note.x * zoom, note.y * zoom),
            vec2(
                crate::geometry::NOTE_WIDTH * zoom,
                crate::canvas::layout::note_total_height(&ctx, &note, zoom),
            ),
        );
        let image = Rect::from_min_size(
            pos2(location.x * zoom, location.y * zoom),
            vec2(
                location.width * zoom,
                (location.width / location.aspect) * zoom,
            ),
        );
        let cases = [
            (
                InlineTarget::NoteTitle(note.id.clone()),
                crate::canvas::layout::note_title_screen_pos(card, zoom),
                208.0,
            ),
            (
                InlineTarget::NoteText(note.id.clone()),
                crate::canvas::layout::note_body_screen_pos(card, zoom),
                208.0,
            ),
            (
                InlineTarget::LocationTitle(location.id.clone()),
                crate::canvas::layout::location_title_screen_pos(image, zoom),
                276.0,
            ),
        ];
        for (target, drawn_pos, field_width) in cases {
            let origin = inline_text_origin(&ctx, &project, camera, viewport, &target)
                .expect("inline origin");
            let rect =
                inline_text_rect(&ctx, &project, camera, viewport, &target).expect("inline rect");
            assert_close(origin.x, drawn_pos.x, 1e-3);
            assert_close(origin.y, drawn_pos.y, 1e-3);
            assert_close(rect.min.x + inset, origin.x, 1e-3);
            assert_close(rect.min.y + inset, origin.y, 1e-3);
            assert_close(rect.width(), field_width * zoom + 2.0 * inset, 1e-3);
        }
    }
}

#[test]
fn note_chrome_height_matches_geometry_estimate_and_redesign_metrics() {
    let project = demo_project();
    let note = project.notes[1].clone();
    let ctx = headless_ctx();
    let chrome = crate::canvas::layout::note_chrome_height();
    assert_close(chrome, crate::geometry::NOTE_BASE_HEIGHT, 1e-3);
    assert_close(crate::geometry::NOTE_BASE_HEIGHT, 70.225, 1e-6);
    assert_close(crate::canvas::layout::note_title_top_offset(), 12.0, 1e-6);
    assert_close(crate::canvas::layout::note_title_box_height(), 17.625, 1e-6);
    assert_close(crate::canvas::layout::note_body_top_offset(), 31.625, 1e-6);
    assert_close(crate::canvas::layout::PLAQUE_TEXT_LEFT, 10.0, 1e-6);
    assert_close(crate::canvas::layout::PLAQUE_TEXT_TOP, 9.0, 1e-6);
    assert_close(crate::canvas::layout::PLAQUE_TEXT_SIDE_INSET, 24.0, 1e-6);
    assert_close(crate::canvas::layout::PLAQUE_PAD_X, 4.0, 1e-6);
    assert_close(crate::canvas::layout::PLAQUE_TOP_GAP, 2.0, 1e-6);
    assert_close(crate::canvas::layout::PATH_LABEL_NAME_LEFT, 28.0, 1e-6);
    assert_close(crate::canvas::layout::PATH_LABEL_DURATION_LEFT, 44.0, 1e-6);
    for zoom in [0.5_f32, 1.0, 2.0] {
        let total = crate::canvas::layout::note_total_height(&ctx, &note, zoom);
        let body = crate::canvas::layout::note_body_box_height(&ctx, &note, zoom);
        assert_close(total, chrome * zoom + body, 1e-3);
        assert!(total >= (chrome + crate::geometry::NOTE_MIN_TEXT_HEIGHT) * zoom - 1e-3);
    }
    assert_close(
        crate::geometry::note_rect(&note).height,
        crate::geometry::note_height(&note),
        1e-4,
    );
    assert_close(
        crate::geometry::note_height(&note),
        crate::geometry::NOTE_BASE_HEIGHT
            + (crate::geometry::NOTE_MIN_TEXT_HEIGHT).max(
                (note
                    .text
                    .chars()
                    .count()
                    .div_ceil(crate::geometry::NOTE_TEXT_CHARS_PER_LINE) as f32)
                    * crate::geometry::NOTE_TEXT_LINE_HEIGHT
                    + crate::geometry::NOTE_TEXT_LINE_PADDING,
            ),
        1e-3,
    );
}

// ======================================================================
// QA: ресайз заметок — геометрия текста/карточки, ручка, ввод, inline
// ======================================================================

mod note_resize_qa_tests {
    use super::*;
    use crate::app::state::DragKind;
    use crate::canvas::layout;
    use crate::geometry::note_width;
    use crate::theme::palette;
    use egui::Vec2;

    fn qa_note(text: &str) -> Note {
        Note {
            id: NoteId::from("note-qa"),
            x: 40.0,
            y: 60.0,
            width: NOTE_DEFAULT_WIDTH,
            height: None,
            tone: NoteTone::Parchment,
            title: "Заголовок заметки".to_owned(),
            text: text.to_owned(),
            z_index: 0,
            group_id: None,
            attachment: None,
            hidden: false,
            locked: false,
        }
    }

    fn qa_single_note_project(note: Note) -> Project {
        Project {
            title: "QA заметка".to_owned(),
            locations: Vec::new(),
            paths: Vec::new(),
            notes: vec![note],
            groups: Vec::new(),
        }
    }

    fn qa_visit_shape(shape: &egui::Shape, visit: &mut impl FnMut(&egui::Shape)) {
        visit(shape);
        if let egui::Shape::Vec(children) = shape {
            for child in children {
                qa_visit_shape(child, visit);
            }
        }
    }

    fn qa_render_shapes(
        ctx: &Context,
        viewport: Rect,
        state: &CanvasRenderState<'_>,
        textures: &mut TextureCache,
    ) -> Vec<egui::epaint::ClippedShape> {
        let mut output = ctx.run_ui(input(), |ui| {
            render_canvas(ui.painter(), viewport, state, textures);
        });
        output.textures_delta.clear();
        output.shapes
    }

    /// (text, pos, size, row_count)
    fn qa_text_infos(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Pos2, Vec2, usize)> {
        let mut out = Vec::new();
        for clipped in shapes {
            qa_visit_shape(&clipped.shape, &mut |shape| {
                if let egui::Shape::Text(text) = shape {
                    out.push((
                        text.galley.text().to_owned(),
                        text.pos,
                        text.galley.size(),
                        text.galley.rows.len(),
                    ));
                }
            });
        }
        out
    }

    fn qa_filled_rects(shapes: &[egui::epaint::ClippedShape], fill: Color32) -> Vec<Rect> {
        let mut out = Vec::new();
        for clipped in shapes {
            qa_visit_shape(&clipped.shape, &mut |shape| {
                if let egui::Shape::Rect(rect) = shape
                    && rect.fill == fill
                {
                    out.push(rect.rect);
                }
            });
        }
        out
    }

    fn qa_lines_of_color(shapes: &[egui::epaint::ClippedShape], color: Color32) -> Vec<[Pos2; 2]> {
        let mut out = Vec::new();
        for clipped in shapes {
            qa_visit_shape(&clipped.shape, &mut |shape| {
                if let egui::Shape::LineSegment { points, stroke } = shape
                    && stroke.color == color
                {
                    out.push(*points);
                }
            });
        }
        out
    }

    #[test]
    fn qa_note_body_text_wraps_once_in_world_scale_and_height_is_linear_in_zoom() {
        let ctx = headless_ctx();
        let text = "Длинный текст заметки, который не помещается в одну строку при ширине по умолчанию и переносится по словам. ".repeat(4)
            + "\nЖёсткий перенос после новой строки.";
        let note = qa_note(&text);
        let body = layout::note_body_text(&ctx, &note);
        assert!(
            body.line_count >= 5,
            "long text must wrap into many lines: {}",
            body.line_count
        );
        assert_eq!(
            body.lines.len(),
            body.line_count,
            "NoteBodyText::lines must contain exactly line_count lines"
        );
        assert!(
            body.lines
                .iter()
                .any(|line| line.contains("Жёсткий перенос")),
            "newlines must survive wrapping: {:?}",
            body.lines
        );
        let line_height = layout::note_body_line_height_world();
        assert_close(
            line_height,
            TextRole::NoteBody.style().line_height_px(1.0),
            1.0e-6,
        );
        let expected_body_box = (body.line_count as f32 * line_height
            + 2.0 * layout::NOTE_BODY_PAD_Y)
            .max(crate::geometry::NOTE_MIN_TEXT_HEIGHT);
        assert_close(body.body_box_world, expected_body_box, 1.0e-3);
        assert_close(
            layout::note_body_box_world(&ctx, &note),
            body.body_box_world,
            1.0e-6,
        );

        let chrome = layout::note_chrome_height();
        let required_world = chrome + body.body_box_world;
        let effective = layout::note_effective_height_world(&ctx, &note);
        assert_close(
            effective,
            required_world.max(crate::model::MIN_NOTE_HEIGHT),
            1.0e-3,
        );

        // Высота линейна по zoom на всём диапазоне 0.35..=2.2 — без скачков.
        let zooms = [0.35_f32, 0.5, 0.7, 0.85, 1.0, 1.2, 1.5, 1.8, 2.0, 2.2];
        for zoom in zooms {
            let total = layout::note_total_height(&ctx, &note, zoom);
            assert_close(total, effective * zoom, 1.0e-3);
            assert_close(
                layout::note_body_box_height(&ctx, &note, zoom),
                body.body_box_world * zoom,
                1.0e-3,
            );
            // Каждая строка остаётся однострочной галереей без переносов на любом zoom.
            for line in &body.lines {
                if line.is_empty() {
                    continue;
                }
                let galley = layout_text(
                    &ctx,
                    line,
                    TextRole::NoteBody.style(),
                    zoom,
                    Color32::WHITE,
                    TextWrap::none(),
                );
                assert_eq!(
                    galley.rows.len(),
                    1,
                    "zoom {zoom}: line {line:?} must stay a single row"
                );
                assert_eq!(galley.text(), line.as_str());
            }
            // Повторный вызов раскладки в мировом масштабе даёт тот же результат.
            let again = layout::note_body_text(&ctx, &note);
            assert_eq!(again.lines, body.lines, "zoom {zoom}: wraps must be stable");
            assert_eq!(again.line_count, body.line_count);
        }
        for pair in zooms.windows(2) {
            let delta = layout::note_total_height(&ctx, &note, pair[1])
                - layout::note_total_height(&ctx, &note, pair[0]);
            assert_close(delta, effective * (pair[1] - pair[0]), 1.0e-3);
        }

        // В отрисованной карточке каждая строка тела рисуется отдельной
        // однострочной галереей на точной мировой сетке; позиции и число строк
        // одинаковы на 0.35, 1.0 и 2.2.
        let project = qa_single_note_project(note.clone());
        let assets = AssetStore::default();
        let overlay = CanvasOverlay::new();
        let viewport = input_viewport();
        for zoom in [0.35_f32, 1.0, 2.2] {
            let mut textures = TextureCache::with_budget(1_000_000);
            let camera = Camera::new(0.0, 0.0, zoom);
            let state = CanvasRenderState::new(&project, &assets, camera, TabId::new(1), &overlay);
            let shapes = qa_render_shapes(&ctx, viewport, &state, &mut textures);
            let infos = qa_text_infos(&shapes);
            let card = Rect::from_min_size(
                pos2(note.x * zoom, note.y * zoom),
                vec2(
                    note_width(&note) * zoom,
                    layout::note_total_height(&ctx, &note, zoom),
                ),
            );
            let expected_pos = layout::note_body_screen_pos(card, zoom);
            let line_height = layout::note_body_line_height_world() * zoom;
            let non_empty: Vec<(usize, &String)> = body
                .lines
                .iter()
                .enumerate()
                .filter(|(_, line)| !line.is_empty())
                .collect();
            for (index, line) in &non_empty {
                let expected_y = expected_pos.y + *index as f32 * line_height;
                let found = infos.iter().any(|(text, pos, _, rows)| {
                    text == *line
                        && (pos.x - expected_pos.x).abs() <= 0.6
                        && (pos.y - expected_y).abs() <= 0.6
                        && *rows == 1
                });
                assert!(
                    found,
                    "zoom {zoom}: body line {index} {line:?} must be painted at ({}, {expected_y}); painted: {:?}",
                    expected_pos.x,
                    infos
                        .iter()
                        .map(|(text, pos, _, rows)| (text.clone(), *pos, *rows))
                        .collect::<Vec<_>>()
                );
            }
            let mut body_shapes = 0usize;
            for (text, pos, _, rows) in &infos {
                if body.lines.iter().any(|line| line == text)
                    && (pos.x - expected_pos.x).abs() <= 0.6
                {
                    assert_eq!(
                        *rows, 1,
                        "zoom {zoom}: each body line must be a single-row galley"
                    );
                    body_shapes += 1;
                }
            }
            assert_eq!(
                body_shapes,
                non_empty.len(),
                "zoom {zoom}: every non-empty body line must be painted once"
            );

            // Подвал прижат к нижнему краю и на автовысоте.
            let colors = palette::note_colors(note.tone);
            let lines = qa_lines_of_color(&shapes, colors.foot_line);
            let expected_footer_y = card.bottom() - layout::note_footer_bottom_inset_world() * zoom;
            assert!(
                lines.iter().any(|[a, b]| {
                    (a.y - b.y).abs() <= 0.01
                        && (a.y - expected_footer_y).abs() <= 0.6
                        && (a.x - b.x).abs() >= 100.0 * zoom
                }),
                "zoom {zoom}: footer divider at {expected_footer_y} not painted: {lines:?}"
            );
            // Фон карточки имеет эффективную высоту (не высоту только текста).
            let cards = qa_filled_rects(&shapes, colors.bg);
            assert!(
                cards.iter().any(|rect| {
                    (rect.left() - card.left()).abs() <= 0.6
                        && (rect.top() - card.top()).abs() <= 0.6
                        && (rect.width() - card.width()).abs() <= 0.6
                        && (rect.height() - card.height()).abs() <= 0.6
                }),
                "zoom {zoom}: card background {card:?} not painted, got {cards:?}"
            );
        }

        // Явная высота больше требуемой: карточка выше, низ остаётся у подвала.
        let explicit = effective + 120.0;
        assert!(explicit <= crate::model::MAX_NOTE_HEIGHT);
        let mut tall = note.clone();
        tall.height = Some(explicit);
        assert_close(
            layout::note_effective_height_world(&ctx, &tall),
            explicit,
            1.0e-3,
        );
        for zoom in [0.35_f32, 1.0, 1.37, 2.2] {
            assert_close(
                layout::note_total_height(&ctx, &tall, zoom),
                explicit * zoom,
                1.0e-3,
            );
        }
        assert_close(
            layout::note_effective_height_world_with_body(&tall, 200.0),
            (chrome + 200.0)
                .max(explicit)
                .max(crate::model::MIN_NOTE_HEIGHT),
            1.0e-3,
        );
        // Явная высота ниже требуемой не сжимает карточку.
        let mut short_explicit = note.clone();
        short_explicit.height = Some(crate::model::MIN_NOTE_HEIGHT);
        assert_close(
            layout::note_effective_height_world(&ctx, &short_explicit),
            required_world.max(crate::model::MIN_NOTE_HEIGHT),
            1.0e-3,
        );
        // layout::note_explicit_height клампится в [MIN_NOTE_HEIGHT, MAX_NOTE_HEIGHT]:
        // огромная явная высота не раздувает карточку выше 900, крошечная — не сжимает.
        let mut huge_explicit = note.clone();
        huge_explicit.height = Some(100_000.0);
        assert_close(
            layout::note_effective_height_world(&ctx, &huge_explicit),
            crate::model::MAX_NOTE_HEIGHT,
            1.0e-3,
        );
        assert_close(
            layout::note_total_height(&ctx, &huge_explicit, 1.0),
            crate::model::MAX_NOTE_HEIGHT,
            1.0e-3,
        );
        let mut tiny_explicit = note.clone();
        tiny_explicit.height = Some(1.0);
        assert_close(
            layout::note_effective_height_world(&ctx, &tiny_explicit),
            required_world.max(crate::model::MIN_NOTE_HEIGHT),
            1.0e-3,
        );
    }

    #[test]
    fn qa_narrowing_note_width_changes_wraps_and_required_height() {
        let ctx = headless_ctx();
        let text = "Переносы строк зависят от ширины карточки заметки и не должны ломаться при изменении ширины. ".repeat(4);
        let mut narrow = qa_note(&text);
        narrow.width = crate::model::MIN_NOTE_WIDTH;
        let mut standard = qa_note(&text);
        standard.width = NOTE_DEFAULT_WIDTH;
        let mut wide = qa_note(&text);
        wide.width = crate::model::MAX_NOTE_WIDTH;

        assert_close(
            layout::note_text_width(&narrow),
            MIN_NOTE_WIDTH - 2.0 * layout::NOTE_PAD_X,
            1.0e-4,
        );
        assert_close(
            layout::note_text_width(&standard),
            NOTE_DEFAULT_WIDTH - 2.0 * layout::NOTE_PAD_X,
            1.0e-4,
        );
        assert_close(
            layout::note_text_width(&wide),
            MAX_NOTE_WIDTH - 2.0 * layout::NOTE_PAD_X,
            1.0e-4,
        );

        let narrow_body = layout::note_body_text(&ctx, &narrow);
        let standard_body = layout::note_body_text(&ctx, &standard);
        let wide_body = layout::note_body_text(&ctx, &wide);
        assert!(
            narrow_body.line_count > standard_body.line_count
                && standard_body.line_count > wide_body.line_count,
            "narrow={} standard={} wide={}",
            narrow_body.line_count,
            standard_body.line_count,
            wide_body.line_count
        );
        assert_ne!(narrow_body.lines, standard_body.lines);
        assert_ne!(standard_body.lines, wide_body.lines);
        assert_eq!(narrow_body.lines.len(), narrow_body.line_count);
        assert_eq!(standard_body.lines.len(), standard_body.line_count);
        assert_eq!(wide_body.lines.len(), wide_body.line_count);
        assert!(narrow_body.body_box_world > standard_body.body_box_world);
        assert!(standard_body.body_box_world > wide_body.body_box_world);
        let narrow_len = layout::note_effective_height_world(&ctx, &narrow);
        let standard_len = layout::note_effective_height_world(&ctx, &standard);
        let wide_len = layout::note_effective_height_world(&ctx, &wide);
        assert!(
            narrow_len > standard_len && standard_len > wide_len,
            "effective heights: narrow={narrow_len} standard={standard_len} wide={wide_len}"
        );
        // Оценка geometry для того же текста тоже растёт при сужении.
        assert!(crate::geometry::note_height(&narrow) > crate::geometry::note_height(&standard));
        assert!(crate::geometry::note_height(&standard) > crate::geometry::note_height(&wide));
    }

    #[test]
    fn qa_explicit_height_pins_footer_to_bottom_and_keeps_text_at_top() {
        let ctx = headless_ctx();
        let mut note = qa_note("Коротко");
        note.height = Some(320.0);
        let effective = layout::note_effective_height_world(&ctx, &note);
        assert_close(effective, 320.0, 1.0e-3);
        let project = qa_single_note_project(note.clone());
        let assets = AssetStore::default();
        let overlay = CanvasOverlay::new();
        let viewport = input_viewport();
        let zoom = 1.0_f32;
        let camera = Camera::new(0.0, 0.0, zoom);
        let state = CanvasRenderState::new(&project, &assets, camera, TabId::new(1), &overlay);
        let mut textures = TextureCache::with_budget(1_000_000);
        let shapes = qa_render_shapes(&ctx, viewport, &state, &mut textures);

        let card = Rect::from_min_size(
            pos2(note.x * zoom, note.y * zoom),
            vec2(note_width(&note) * zoom, 320.0 * zoom),
        );
        let info = qa_text_infos(&shapes);
        let (_, text_pos, text_size, _) = info
            .iter()
            .find(|(text, ..)| text == "Коротко")
            .expect("note body must be painted");
        let expected_body_pos = layout::note_body_screen_pos(card, zoom);
        assert_close(text_pos.x, expected_body_pos.x, 1.0e-3);
        assert_close(text_pos.y, expected_body_pos.y, 1.0e-3);
        assert!(
            text_pos.y < card.top() + 80.0,
            "body text must stay anchored to the top, y={}",
            text_pos.y
        );

        let colors = palette::note_colors(note.tone);
        let lines = qa_lines_of_color(&shapes, colors.foot_line);
        let expected_footer_y = card.bottom() - layout::note_footer_bottom_inset_world() * zoom;
        let footer = lines
            .iter()
            .find(|[a, b]| {
                (a.y - b.y).abs() <= 0.01
                    && (a.y - expected_footer_y).abs() <= 0.6
                    && (a.x - b.x).abs() >= 150.0
            })
            .unwrap_or_else(|| {
                panic!("footer divider must be pinned to the card bottom at {expected_footer_y}: {lines:?}")
            });
        let text_bottom = text_pos.y + text_size.y;
        assert!(
            footer[0].y - text_bottom > 80.0,
            "explicit extra height must sit between body and footer: footer={} text_bottom={text_bottom}",
            footer[0].y
        );

        // Сравнение с автовысотой: текст сверху там и там, но карточка ниже.
        let mut auto = note.clone();
        auto.height = None;
        let auto_effective = layout::note_effective_height_world(&ctx, &auto);
        assert!(auto_effective < effective);
        assert_close(
            layout::note_total_height(&ctx, &auto, zoom),
            auto_effective * zoom,
            1.0e-3,
        );
        // Фон карточки нарисован с явной высотой 320.
        let cards = qa_filled_rects(&shapes, colors.bg);
        assert!(cards.iter().any(
            |rect| (rect.height() - 320.0).abs() <= 0.6 && (rect.width() - 236.0).abs() <= 0.6
        ));
    }

    #[test]
    fn qa_note_resize_handle_visible_only_for_selected_note_and_hover_color() {
        let ctx = headless_ctx();
        let project = demo_project();
        let note_2 = project.notes[1].clone();
        let note_1 = project.notes[0].clone();
        let assets = AssetStore::default();
        let viewport = input_viewport();
        let zoom = 1.0_f32;
        let camera = Camera::new(0.0, 0.0, zoom);

        let expected_center = pos2(
            note_2.x + note_width(&note_2),
            note_2.y + layout::note_effective_height_world(&ctx, &note_2),
        );

        let mut overlay = CanvasOverlay::new();
        assert!(
            !overlay.show_note_resize_handles,
            "default overlay hides note handles"
        );
        overlay.apply_selection(&Selection::Note(note_2.id.clone()), &project);
        assert!(overlay.show_note_resize_handles);
        let mut textures = TextureCache::with_budget(1_000_000);
        let state = CanvasRenderState::new(&project, &assets, camera, TabId::new(1), &overlay);
        let shapes = qa_render_shapes(&ctx, viewport, &state, &mut textures);
        let handle_fill = palette().resize_bg;
        let handles: Vec<Rect> = qa_filled_rects(&shapes, handle_fill)
            .into_iter()
            .filter(|rect| {
                (rect.width() - 10.0).abs() <= 0.5 && (rect.height() - 10.0).abs() <= 0.5
            })
            .collect();
        assert_eq!(
            handles.len(),
            1,
            "only the selected note must show a handle: {handles:?}"
        );
        assert_close(handles[0].center().x, expected_center.x, 0.6);
        assert_close(handles[0].center().y, expected_center.y, 0.6);
        let note_1_center = pos2(
            note_1.x + note_width(&note_1),
            note_1.y + layout::note_effective_height_world(&ctx, &note_1),
        );
        assert!(
            (handles[0].center().x - note_1_center.x).abs() > 1.0
                || (handles[0].center().y - note_1_center.y).abs() > 1.0,
            "unselected note must not show a handle"
        );

        // Hover-цвет ручки.
        overlay.hover_note_resize_handle = Some(note_2.id.clone());
        let state = CanvasRenderState::new(&project, &assets, camera, TabId::new(1), &overlay);
        let shapes = qa_render_shapes(&ctx, viewport, &state, &mut textures);
        let hover_handles: Vec<Rect> = qa_filled_rects(&shapes, palette().resize_bg_hover)
            .into_iter()
            .filter(|rect| {
                (rect.width() - 10.0).abs() <= 0.5 && (rect.height() - 10.0).abs() <= 0.5
            })
            .collect();
        assert_eq!(
            hover_handles.len(),
            1,
            "hovered note handle must use hover fill: {hover_handles:?}"
        );
        assert_close(hover_handles[0].center().x, expected_center.x, 0.6);
        assert_close(hover_handles[0].center().y, expected_center.y, 0.6);
        assert!(
            qa_filled_rects(&shapes, handle_fill)
                .into_iter()
                .all(|rect| (rect.width() - 10.0).abs() > 0.5 || (rect.height() - 10.0).abs() > 0.5),
            "non-hover fill must not remain when hovered"
        );

        // Другое выделение (локация/группа/multi) скрывает ручку заметки.
        overlay.hover_note_resize_handle = None;
        overlay.apply_selection(
            &Selection::Location(project.locations[0].id.clone()),
            &project,
        );
        assert!(!overlay.show_note_resize_handles);
        let state = CanvasRenderState::new(&project, &assets, camera, TabId::new(1), &overlay);
        let shapes = qa_render_shapes(&ctx, viewport, &state, &mut textures);
        assert!(
            qa_filled_rects(&shapes, handle_fill)
                .into_iter()
                .all(|rect| (rect.width() - 10.0).abs() > 0.5 || (rect.height() - 10.0).abs() > 0.5),
            "location selection must not show a note handle"
        );
        let blocks = HashSet::from([
            crate::app::state::BlockRef::Note(note_2.id.clone()),
            crate::app::state::BlockRef::Location(project.locations[0].id.clone()),
        ]);
        overlay.apply_selection(&Selection::Multi(blocks), &project);
        assert!(
            !overlay.show_note_resize_handles,
            "multi-selection hides note handle"
        );

        // CanvasState::apply_to_overlay переносит hover и переопределяет флаг.
        let mut state = CanvasState::new();
        state.show_note_resize_handles = Some(false);
        state.hover.note_resize_handle = Some(note_2.id.clone());
        let mut overlay = CanvasOverlay::new();
        overlay.apply_selection(&Selection::Note(note_2.id.clone()), &project);
        assert!(overlay.show_note_resize_handles);
        state.apply_to_overlay(&mut overlay);
        assert!(
            !overlay.show_note_resize_handles,
            "Some(false) must override"
        );
        assert_eq!(overlay.hover_note_resize_handle, Some(note_2.id.clone()));
        state.show_note_resize_handles = Some(true);
        state.apply_to_overlay(&mut overlay);
        assert!(overlay.show_note_resize_handles);
        state.show_note_resize_handles = None;
        overlay.apply_selection(&Selection::Note(note_2.id.clone()), &project);
        state.apply_to_overlay(&mut overlay);
        assert!(
            overlay.show_note_resize_handles,
            "None must keep overlay selection flag"
        );
    }

    #[test]
    fn qa_note_resize_handle_input_gates_hover_click_drag_clamps_and_esc() {
        let note_2 = NoteId::from("note-2");
        let loc_a = LocationId::from("loc-a");
        let mut tab = input_tab();
        let note = tab
            .project
            .notes
            .iter()
            .find(|note| note.id == note_2)
            .expect("note-2")
            .clone();
        assert_eq!(note.x, 420.0);
        assert_eq!(note.y, 330.0);
        let handle = [
            note.x + note_width(&note),
            note.y + crate::geometry::note_height(&note),
        ];
        assert_eq!(
            handle,
            [
                420.0 + NOTE_DEFAULT_WIDTH,
                330.0 + crate::geometry::note_height(&note)
            ]
        );
        let mut state = CanvasState::new();
        tab.history.clear();

        // Без выделения ручки нет: hover — обычная заметка.
        hover_world(&mut tab, &mut state, handle);
        assert_eq!(state.hover.note_resize_handle, None);
        assert_eq!(state.hover.note, Some(note_2.clone()));
        assert_eq!(state.show_note_resize_handles, Some(false));

        // Выбор заметки кликом по телу.
        click_world(&mut tab, &mut state, [500.0, 360.0], SelectModifiers::NONE);
        assert_eq!(tab.selection, Selection::Note(note_2.clone()));
        assert!(tab.inline_edit.is_none());
        tab.history.clear();

        // Ручка под курсором перехватывает hover и показывает флаг.
        hover_world(&mut tab, &mut state, handle);
        assert_eq!(state.hover.note_resize_handle, Some(note_2.clone()));
        assert_eq!(state.hover.note, None);
        assert_eq!(state.hover.location, None);
        assert_eq!(state.show_note_resize_handles, Some(true));

        // Не-Select инструмент: ручки нет, press не начинает ResizeNote.
        tab.tool = Tool::Hand;
        hover_world(&mut tab, &mut state, handle);
        assert_eq!(state.hover.note_resize_handle, None);
        assert_eq!(state.show_note_resize_handles, Some(false));
        press_world(&mut tab, &mut state, handle, SelectModifiers::NONE);
        assert!(tab.drag.is_none());
        assert!(matches!(state.capture, Some(PointerCapture::Pan { .. })));
        release_world(&mut tab, &mut state, handle, SelectModifiers::NONE);
        assert!(state.capture.is_none());
        tab.tool = Tool::Select;

        // Другое выделение: ручка не активна.
        tab.selection = Selection::Location(loc_a.clone());
        hover_world(&mut tab, &mut state, handle);
        assert_eq!(state.hover.note_resize_handle, None);
        assert_eq!(state.show_note_resize_handles, Some(false));
        tab.selection = Selection::Note(note_2.clone());

        // Клик по ручке не двигает заметку, не открывает inline и не пишет историю.
        press_world(&mut tab, &mut state, handle, SelectModifiers::NONE);
        assert_eq!(
            tab.drag.as_ref().expect("resize drag").kind,
            DragKind::ResizeNote(note_2.clone())
        );
        assert!(matches!(
            state.capture,
            Some(PointerCapture::Drag { started: false, .. })
        ));
        assert!(tab.history.in_transaction());
        release_world(&mut tab, &mut state, handle, SelectModifiers::NONE);
        assert!(tab.drag.is_none());
        assert!(state.capture.is_none());
        assert_eq!(tab.history.undo_len(), 0);
        assert!(tab.inline_edit.is_none());
        assert_eq!(
            tab.project
                .notes
                .iter()
                .find(|n| n.id == note_2)
                .expect("note-2"),
            &note
        );

        // Двойной клик по ручке не открывает inline-редактор.
        let double = CanvasInput::double_click(screen_at(&tab, handle), SelectModifiers::NONE);
        handle_canvas_input(&mut tab, &mut state, input_viewport(), &double);
        assert!(
            tab.inline_edit.is_none(),
            "double click on handle must not open inline"
        );
        assert!(tab.drag.is_none());
        assert_eq!(tab.history.undo_len(), 0);
        assert_eq!(
            tab.project
                .notes
                .iter()
                .find(|n| n.id == note_2)
                .expect("note-2"),
            &note
        );

        // Перетаскивание ручки: суммарная дельта, без дрейфа, одна запись истории.
        let start_height = crate::geometry::note_height(&note);
        press_world(&mut tab, &mut state, handle, SelectModifiers::NONE);
        assert_close(
            tab.drag.as_ref().expect("drag").start_height,
            start_height,
            1.0e-4,
        );
        drag_world(
            &mut tab,
            &mut state,
            [handle[0] + 100.0, handle[1] + 60.0],
            SelectModifiers::NONE,
        );
        {
            let resized = tab
                .project
                .notes
                .iter()
                .find(|n| n.id == note_2)
                .expect("note-2");
            assert_eq!(resized.width, NOTE_DEFAULT_WIDTH + 100.0);
            assert_close(
                resized.height.expect("explicit height"),
                start_height + 60.0,
                1.0e-2,
            );
            assert_eq!((resized.x, resized.y), (note.x, note.y));
            assert!(
                resized.height.expect("height") >= crate::geometry::note_height(resized) - 1.0e-2
            );
            assert_eq!(tab.selection, Selection::Note(note_2.clone()));
            assert_eq!(tab.history.undo_len(), 0);
        }
        drag_world(
            &mut tab,
            &mut state,
            [handle[0] + 40.0, handle[1] + 20.0],
            SelectModifiers::NONE,
        );
        {
            let resized = tab
                .project
                .notes
                .iter()
                .find(|n| n.id == note_2)
                .expect("note-2");
            assert_eq!(
                resized.width,
                NOTE_DEFAULT_WIDTH + 40.0,
                "total delta, no drift"
            );
            assert_close(resized.height.expect("height"), start_height + 20.0, 1.0e-2);
        }
        release_world(
            &mut tab,
            &mut state,
            [handle[0] + 40.0, handle[1] + 20.0],
            SelectModifiers::NONE,
        );
        assert!(tab.drag.is_none());
        assert_eq!(tab.history.undo_len(), 1);
        let resized_final = tab
            .project
            .notes
            .iter()
            .find(|n| n.id == note_2)
            .expect("note-2")
            .clone();
        assert!(tab.undo());
        assert_eq!(
            tab.project
                .notes
                .iter()
                .find(|n| n.id == note_2)
                .expect("note-2"),
            &note
        );
        assert!(tab.redo());
        assert_eq!(
            tab.project
                .notes
                .iter()
                .find(|n| n.id == note_2)
                .expect("note-2"),
            &resized_final
        );

        // Клампы min/max при перетаскивании.
        let mut tab = input_tab();
        let mut state = CanvasState::new();
        tab.selection = Selection::Note(note_2.clone());
        tab.history.clear();
        press_world(&mut tab, &mut state, handle, SelectModifiers::NONE);
        drag_world(
            &mut tab,
            &mut state,
            [handle[0] - 1000.0, handle[1] - 1000.0],
            SelectModifiers::NONE,
        );
        {
            let resized = tab
                .project
                .notes
                .iter()
                .find(|n| n.id == note_2)
                .expect("note-2");
            assert_eq!(resized.width, crate::model::MIN_NOTE_WIDTH);
            let required = crate::geometry::note_height(&Note {
                width: resized.width,
                height: None,
                ..resized.clone()
            });
            assert!(crate::geometry::note_height(resized) >= required - 1.0e-2);
            assert!(resized.height.expect("height") >= required - 1.0e-2);
        }
        drag_world(
            &mut tab,
            &mut state,
            [handle[0] + 5000.0, handle[1] + 5000.0],
            SelectModifiers::NONE,
        );
        {
            let resized = tab
                .project
                .notes
                .iter()
                .find(|n| n.id == note_2)
                .expect("note-2");
            assert_eq!(resized.width, crate::model::MAX_NOTE_WIDTH);
            assert_eq!(resized.height, Some(crate::model::MAX_NOTE_HEIGHT));
        }
        release_world(
            &mut tab,
            &mut state,
            [handle[0] + 5000.0, handle[1] + 5000.0],
            SelectModifiers::NONE,
        );
        assert_eq!(tab.history.undo_len(), 1);

        // Esc во время перетаскивания ручки отменяет drag и восстанавливает проект.
        let mut tab = input_tab();
        let mut state = CanvasState::new();
        tab.selection = Selection::Note(note_2.clone());
        let original = tab.project.clone();
        tab.history.clear();
        press_world(&mut tab, &mut state, handle, SelectModifiers::NONE);
        drag_world(
            &mut tab,
            &mut state,
            [handle[0] + 50.0, handle[1] + 30.0],
            SelectModifiers::NONE,
        );
        assert_ne!(tab.project, original);
        key_input(&mut tab, &mut state, Key::Escape);
        assert_eq!(tab.project, original);
        assert!(tab.drag.is_none());
        assert!(state.capture.is_none());
        assert_eq!(tab.history.undo_len(), 0);
        assert!(!tab.history.in_transaction());
    }

    #[test]
    fn qa_measured_note_heights_drive_handle_hit_test_and_drag_start() {
        let ctx = headless_ctx();
        let mut project = demo_project();
        let note_id = NoteId::from("note-2");
        let text = "Ш".repeat(300);
        let index = project
            .notes
            .iter()
            .position(|note| note.id == note_id)
            .expect("note-2");
        project.notes[index].text = text.clone();
        project.notes[index].x = 120.0;
        project.notes[index].y = 80.0;
        let note = project.notes[index].clone();
        let estimated = crate::geometry::note_height(&note);
        let measured = layout::note_effective_height_world(&ctx, &note);
        assert!(
            (measured - estimated).abs() > 2.0 * crate::geometry::RESIZE_HANDLE_RADIUS,
            "test needs measured != estimated: measured={measured}, estimated={estimated}"
        );

        let mut tab = menu_tab(project);
        tab.selection = Selection::Note(note_id.clone());
        tab.history.clear();
        let mut state = CanvasState::new();
        let viewport = input_viewport();
        let measured_handle = [note.x + note_width(&note), note.y + measured];
        let estimated_handle = [note.x + note_width(&note), note.y + estimated];

        // Чистый путь использует оценку geometry::note_height.
        let pointer_est = screen_at(&tab, estimated_handle);
        handle_canvas_input(
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::hover(pointer_est),
        );
        assert_eq!(
            state.hover.note_resize_handle,
            Some(note_id.clone()),
            "pure input must hit the estimated handle"
        );
        let pointer_measured = screen_at(&tab, measured_handle);
        handle_canvas_input(
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::hover(pointer_measured),
        );
        assert_eq!(
            state.hover.note_resize_handle, None,
            "pure input must not hit the measured-only handle"
        );

        // Измеренный путь использует measured height для hover и drag.
        handle_canvas_input_with_measured_labels(
            &ctx,
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::hover(pointer_measured),
        );
        assert_eq!(state.hover.note_resize_handle, Some(note_id.clone()));
        handle_canvas_input_with_measured_labels(
            &ctx,
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::press(pointer_measured, SelectModifiers::NONE),
        );
        let session = tab.drag.as_ref().expect("measured resize drag must start");
        assert_eq!(session.kind, DragKind::ResizeNote(note_id.clone()));
        assert_close(session.start_height, measured, 1.0e-3);
        assert!(tab.history.in_transaction());

        let moved_pointer = screen_at(&tab, [measured_handle[0] + 60.0, measured_handle[1] + 40.0]);
        handle_canvas_input_with_measured_labels(
            &ctx,
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::drag(moved_pointer, SelectModifiers::NONE),
        );
        {
            let resized = tab
                .project
                .notes
                .iter()
                .find(|n| n.id == note_id)
                .expect("note-2");
            assert_eq!(resized.width, NOTE_DEFAULT_WIDTH + 60.0);
            assert_close(resized.height.expect("height"), measured + 40.0, 1.0e-2);
            assert_eq!((resized.x, resized.y), (note.x, note.y));
        }
        handle_canvas_input_with_measured_labels(
            &ctx,
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::release(moved_pointer, SelectModifiers::NONE),
        );
        assert!(tab.drag.is_none());
        assert_eq!(tab.history.undo_len(), 1);
        assert!(tab.undo());
        assert_eq!(
            tab.project
                .notes
                .iter()
                .find(|n| n.id == note_id)
                .expect("note-2"),
            &note
        );

        // RN-01: при сужении и отрицательной dy высота берётся из ИЗМЕРЕННОЙ
        // требуемой высоты (update_drag_with_note_metrics), а не из оценки.
        let narrow_width = crate::model::MIN_NOTE_WIDTH;
        let narrow_required_measured =
            layout::note_required_height_world_for_text(&ctx, &text, narrow_width);
        let narrow_required_estimate = crate::geometry::note_height(&Note {
            width: narrow_width,
            height: None,
            ..note.clone()
        });
        assert!(
            narrow_required_measured > narrow_required_estimate + 24.0,
            "test needs measured required > estimate: measured={narrow_required_measured}, estimate={narrow_required_estimate}"
        );
        tab.selection = Selection::Note(note_id.clone());
        tab.history.clear();
        let mut state = CanvasState::new();
        let pointer_measured = screen_at(&tab, measured_handle);
        handle_canvas_input_with_measured_labels(
            &ctx,
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::press(pointer_measured, SelectModifiers::NONE),
        );
        assert_eq!(
            tab.drag.as_ref().expect("drag").kind,
            DragKind::ResizeNote(note_id.clone())
        );
        let narrow_target = screen_at(
            &tab,
            [
                measured_handle[0] - (NOTE_DEFAULT_WIDTH - narrow_width),
                measured_handle[1] - 1000.0,
            ],
        );
        handle_canvas_input_with_measured_labels(
            &ctx,
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::drag(narrow_target, SelectModifiers::NONE),
        );
        {
            let resized = tab
                .project
                .notes
                .iter()
                .find(|n| n.id == note_id)
                .expect("note-2");
            assert_eq!(resized.width, narrow_width);
            let height = resized.height.expect("explicit height");
            assert_close(height, narrow_required_measured, 0.05);
            assert!(
                height > narrow_required_estimate + 24.0,
                "height {height} must follow the measured required height {narrow_required_measured}, not the estimate {narrow_required_estimate}"
            );
        }
        handle_canvas_input_with_measured_labels(
            &ctx,
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::release(narrow_target, SelectModifiers::NONE),
        );
        assert!(tab.drag.is_none());
        assert_eq!(tab.history.undo_len(), 1);
        assert!(tab.undo());
        assert_eq!(
            tab.project
                .notes
                .iter()
                .find(|n| n.id == note_id)
                .expect("note-2"),
            &note
        );
    }

    #[test]
    fn qa_inline_geometry_uses_resized_note_width_and_explicit_height() {
        let ctx = headless_ctx();
        let mut project = demo_project();
        let note_id = NoteId::from("note-2");
        let index = project
            .notes
            .iter()
            .position(|note| note.id == note_id)
            .expect("note-2");
        project.notes[index].width = 360.0;
        project.notes[index].height = Some(320.0);
        let note = project.notes[index].clone();
        let effective = layout::note_effective_height_world(&ctx, &note);
        assert_close(effective, 320.0, 1.0e-3);
        let viewport = input_viewport();
        let default_note = Note {
            width: NOTE_DEFAULT_WIDTH,
            ..note.clone()
        };

        for zoom in [0.35_f32, 1.0, 2.2] {
            let camera = Camera::new(0.0, 0.0, zoom);
            let inset = inline_editor_inset(zoom);
            let card = Rect::from_min_size(
                pos2(note.x * zoom, note.y * zoom),
                vec2(
                    note_width(&note) * zoom,
                    layout::note_total_height(&ctx, &note, zoom),
                ),
            );
            let expected_text_width = (360.0 - 2.0 * layout::NOTE_PAD_X) * zoom + 2.0 * inset;

            // NoteTitle: ширина поля следует новой ширине карточки.
            let title_target = InlineTarget::NoteTitle(note_id.clone());
            let title_origin = inline_text_origin(&ctx, &project, camera, viewport, &title_target)
                .expect("note title origin");
            let title_rect = inline_text_rect(&ctx, &project, camera, viewport, &title_target)
                .expect("note title rect");
            let expected_title_origin = layout::note_title_screen_pos(card, zoom);
            assert_close(title_origin.x, expected_title_origin.x, 1.0e-3);
            assert_close(title_origin.y, expected_title_origin.y, 1.0e-3);
            assert_close(title_rect.min.x + inset, title_origin.x, 1.0e-3);
            assert_close(title_rect.min.y + inset, title_origin.y, 1.0e-3);
            assert_close(title_rect.width(), expected_text_width, 1.0e-3);
            assert_close(
                title_rect.height(),
                layout::note_title_box_height() * zoom + 2.0 * inset,
                1.0e-3,
            );
            let default_title_rect = {
                let mut p = project.clone();
                p.notes[index] = default_note.clone();
                inline_text_rect(&ctx, &p, camera, viewport, &title_target).expect("default rect")
            };
            assert!(
                (title_rect.width() - default_title_rect.width()).abs() > 1.0,
                "resized note inline width must differ from default at zoom {zoom}"
            );

            // NoteText: позиция сверху (явная высота не сдвигает текст), ширина новая.
            let text_target = InlineTarget::NoteText(note_id.clone());
            let body_origin = inline_text_origin(&ctx, &project, camera, viewport, &text_target)
                .expect("note text origin");
            let body_rect = inline_text_rect(&ctx, &project, camera, viewport, &text_target)
                .expect("note text rect");
            let expected_body_origin = layout::note_body_screen_pos(card, zoom);
            assert_close(body_origin.x, expected_body_origin.x, 1.0e-3);
            assert_close(body_origin.y, expected_body_origin.y, 1.0e-3);
            assert_close(
                body_origin.y,
                (note.y + layout::note_body_top_offset() + layout::NOTE_BODY_PAD_Y) * zoom,
                1.0e-3,
            );
            assert_close(body_rect.min.x + inset, body_origin.x, 1.0e-3);
            assert_close(body_rect.min.y + inset, body_origin.y, 1.0e-3);
            assert_close(body_rect.width(), expected_text_width, 1.0e-3);
            let expected_body_height = layout::note_body_box_height(&ctx, &note, zoom)
                - 2.0 * layout::NOTE_BODY_PAD_Y * zoom
                + 2.0 * inset;
            assert_close(body_rect.height(), expected_body_height, 1.0e-3);
            assert!(
                body_rect.bottom() <= card.bottom() + inset + 1.0e-3,
                "inline editor must fit the explicit card height at zoom {zoom}"
            );
        }

        // Отрисованный заголовок ресайзнутой заметки совпадает с origin inline.
        let assets = AssetStore::default();
        let overlay = CanvasOverlay::new();
        for zoom in [0.35_f32, 2.2] {
            let mut textures = TextureCache::with_budget(1_000_000);
            let camera = Camera::new(0.0, 0.0, zoom);
            let state = CanvasRenderState::new(&project, &assets, camera, TabId::new(1), &overlay);
            let shapes = qa_render_shapes(&ctx, viewport, &state, &mut textures);
            let infos = qa_text_infos(&shapes);
            let (_, pos, _, _) = infos
                .iter()
                .find(|(text, ..)| text == &note.title)
                .expect("note title must be painted");
            let title_origin = inline_text_origin(
                &ctx,
                &project,
                camera,
                viewport,
                &InlineTarget::NoteTitle(note_id.clone()),
            )
            .expect("title origin");
            assert_close(pos.x, title_origin.x, 1.0e-3);
            assert_close(pos.y, title_origin.y, 1.0e-3);
        }
    }

    #[test]
    fn qa_measured_note_height_drives_selection_inline_target_and_double_click() {
        let ctx = headless_ctx();
        let text = "Ш".repeat(300);
        let mut note = qa_note(&text);
        note.id = NoteId::from("note-measured");
        note.x = 120.0;
        note.y = 80.0;
        let note_id = note.id.clone();
        let project = qa_single_note_project(note.clone());
        let labels = layout_canvas_labels(&ctx, &project);
        let estimated = crate::geometry::note_height(&note);
        let measured = layout::note_effective_height_world(&ctx, &note);
        assert!(
            measured > estimated + 24.0,
            "wide glyphs must need more lines than the estimate: measured={measured}, estimated={estimated}"
        );
        // Точка внутри измеренной карточки ниже оценки, в поле тела.
        let world = [note.x + 40.0, note.y + estimated + 20.0];
        assert!(world[1] < note.y + measured - 2.0);
        let expected_target = InlineTarget::NoteText(note.id.clone());
        let mut heights = std::collections::HashMap::new();
        heights.insert(note.id.clone(), measured);
        assert_eq!(
            inline_target_at_world_with_note_heights(&project, world, &labels, Some(&heights)),
            Some(expected_target.clone())
        );
        assert_eq!(
            inline_target_at_world_with_note_heights(&project, world, &labels, None),
            None,
            "estimate must not reach below the estimated note rect"
        );
        assert_eq!(inline_target_at_world(&project, world, &labels), None);

        let viewport = input_viewport();
        // Чистый путь (оценка) не выбирает заметку в этой точке.
        let mut tab = menu_tab(project.clone());
        let mut state = CanvasState::new();
        tab.history.clear();
        let pointer = screen_at(&tab, world);
        handle_canvas_input(
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::click(pointer, SelectModifiers::NONE),
        );
        assert!(
            !matches!(tab.selection, Selection::Note(_)),
            "pure path must not select the measured-only region: {:?}",
            tab.selection
        );
        // Чистый double-click не открывает inline в этой точке.
        tab.selection = Selection::Note(note_id.clone());
        let mut state = CanvasState::new();
        handle_canvas_input(
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::double_click(pointer, SelectModifiers::NONE),
        );
        assert!(
            tab.inline_edit.is_none(),
            "pure path must not open inline below the estimated rect"
        );
        let _ = crate::app::actions::cancel_inline_edit(&mut tab);
        tab.selection = Selection::None;
        tab.history.clear();

        // Измеренный путь выбирает заметку и открывает NoteText по двойному клику.
        let mut state = CanvasState::new();
        handle_canvas_input_with_measured_labels(
            &ctx,
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::click(pointer, SelectModifiers::NONE),
        );
        assert_eq!(
            tab.selection,
            Selection::Note(note_id.clone()),
            "measured path must select the note in its lower measured region"
        );
        assert!(tab.inline_edit.is_none());
        assert_eq!(tab.history.undo_len(), 0);
        handle_canvas_input_with_measured_labels(
            &ctx,
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::double_click(pointer, SelectModifiers::NONE),
        );
        assert_eq!(
            tab.inline_edit.as_ref().map(|edit| edit.target.clone()),
            Some(expected_target),
            "double click in measured body must open NoteText inline"
        );
        let _ = crate::app::actions::cancel_inline_edit(&mut tab);
        assert!(tab.inline_edit.is_none());
        assert_eq!(tab.history.undo_len(), 0);
        assert_eq!(tab.project, project);
    }
}

// ----------------------------------------------------------------------
// QA: мощные функции редактора — регрессии по критериям приёмки
// ----------------------------------------------------------------------
mod editor_power_qa_tests {
    use super::*;
    use crate::app::state::{DragKind, PATH_TEMPLATE_NAMES, Toast, Tool, default_path_templates};
    use crate::canvas::input::{
        CanvasInput, CanvasKey, CanvasState, InputOutcome, PointerCapture,
        blocks_in_marquee_with_note_heights_and_hidden,
    };
    use crate::canvas::tool_rail::show_path_template_panel;
    use crate::geometry::hit_test::{
        HitTarget, hit_test_anchor_with_hidden, hit_test_with_labels_note_heights_and_hidden,
    };
    use crate::geometry::{note_height, note_rect, path_geometry, path_geometry_with_note_heights};
    use crate::theme::palette;
    use egui::Vec2;
    use egui::epaint::ClippedShape;
    use std::collections::HashMap;

    fn visit_shapes(shape: &egui::Shape, visit: &mut impl FnMut(&egui::Shape)) {
        visit(shape);
        if let egui::Shape::Vec(children) = shape {
            for child in children {
                visit_shapes(child, visit);
            }
        }
    }

    fn frame_shapes(
        ctx: &Context,
        viewport: Rect,
        project: &Project,
        show_hidden: bool,
        overlay: &CanvasOverlay,
    ) -> (CanvasFrameInfo, Vec<ClippedShape>) {
        let assets = AssetStore::default();
        let mut textures = TextureCache::default();
        let state =
            CanvasRenderState::new(project, &assets, Camera::default(), TabId::new(1), overlay)
                .with_show_hidden(show_hidden);
        let mut info = None;
        let mut output = ctx.run_ui(input(), |ui| {
            info = Some(render_canvas(ui.painter(), viewport, &state, &mut textures));
        });
        output.textures_delta.clear();
        (info.expect("render_canvas must run"), output.shapes)
    }

    fn text_positions(shapes: &[ClippedShape]) -> Vec<(String, Pos2, Vec2)> {
        let mut out = Vec::new();
        for clipped in shapes {
            visit_shapes(&clipped.shape, &mut |shape| {
                if let egui::Shape::Text(text) = shape {
                    out.push((text.galley.text().to_owned(), text.pos, text.galley.size()));
                }
            });
        }
        out
    }

    fn text_center(shapes: &[ClippedShape], label: &str) -> Pos2 {
        let (_, pos, size) = text_positions(shapes)
            .into_iter()
            .find(|(text, _, _)| text == label)
            .unwrap_or_else(|| panic!("text {label:?} must be painted"));
        pos + size * 0.5
    }

    fn filled_rects(shapes: &[ClippedShape], fill: Color32) -> Vec<Rect> {
        let mut out = Vec::new();
        for clipped in shapes {
            visit_shapes(&clipped.shape, &mut |shape| {
                if let egui::Shape::Rect(rect) = shape
                    && rect.fill == fill
                {
                    out.push(rect.rect);
                }
            });
        }
        out
    }

    fn project_path<'a>(project: &'a Project, id: &PathId) -> &'a Path {
        project
            .paths
            .iter()
            .find(|path| &path.id == id)
            .expect("path must exist")
    }

    fn anchor_of<'a>(
        project: &'a Project,
        location_id: &LocationId,
        anchor_id: &AnchorId,
    ) -> &'a Anchor {
        project
            .locations
            .iter()
            .find(|location| &location.id == location_id)
            .expect("location must exist")
            .anchors
            .iter()
            .find(|anchor| &anchor.id == anchor_id)
            .expect("anchor must exist")
    }

    fn panel_frame(
        ctx: &Context,
        viewport: Rect,
        state: &mut CanvasState,
    ) -> (InputOutcome, Vec<ClippedShape>) {
        let mut last = None;
        // A newly created egui Area needs a sizing pass; warm it up for 3 frames.
        for _ in 0..3 {
            let mut outcome = None;
            let mut output = ctx.run_ui(input(), |ui| {
                outcome = Some(show_path_template_panel(ui.ctx(), viewport, state));
            });
            output.textures_delta.clear();
            last = Some((outcome.expect("panel must run"), output.shapes));
        }
        last.expect("panel must run")
    }

    fn click_panel(
        ctx: &Context,
        pointer: Pos2,
        viewport: Rect,
        state: &mut CanvasState,
    ) -> InputOutcome {
        click_ui_with(ctx, pointer, |ui| {
            show_path_template_panel(ui.ctx(), viewport, state)
        })
    }

    // ------------------------------------------------------------------
    // Критерий 1: панель шаблонов путей (3 кнопки, переключение, state)
    // ------------------------------------------------------------------

    #[test]
    fn path_template_panel_switches_three_templates_and_saves_params_in_state() {
        let ctx = headless_ctx();
        let viewport = input_viewport();
        let mut state = CanvasState::new();
        assert_eq!(state.path_templates, default_path_templates());
        assert_eq!(state.selected_path_template, 0);
        assert_eq!(*state.active_path_template(), PathTemplate::default());
        assert_eq!(PATH_TEMPLATE_NAMES, ["Дорога", "Тропа", "Тайная тропа"]);

        let (outcome, shapes) = panel_frame(&ctx, viewport, &mut state);
        assert_eq!(outcome, InputOutcome::default());
        let texts: Vec<String> = text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        for name in PATH_TEMPLATE_NAMES {
            assert!(
                texts.iter().any(|text| text == name),
                "panel must show template button {name}"
            );
        }
        assert!(texts.iter().any(|text| text == "Форма"));
        assert!(texts.iter().any(|text| text == "Прохождение"));
        assert!(texts.iter().any(|text| text == "В обе стороны"));

        // Switch to the second built-in template («Тропа»).
        let trail_center = text_center(&shapes, "Тропа");
        let outcome = click_panel(&ctx, trail_center, viewport, &mut state);
        assert!(outcome.repaint);
        assert_eq!(state.selected_path_template, 1);
        let trail = *state.active_path_template();
        assert_eq!(trail.kind, PathKind::Trail);
        assert_eq!(trail.shape, PathShape::Flex);
        assert_eq!(trail.routing, PathRouting::Over);
        assert!(!trail.bidirectional);
        assert_eq!(state.path_templates[0], PathTemplate::default());
        assert_eq!(state.path_templates[2].kind, PathKind::Secret);
        assert_eq!(state.path_templates[2].shape, PathShape::Angular);

        // Direction toggle writes only into the selected template.
        let (_, shapes) = panel_frame(&ctx, viewport, &mut state);
        let bidir_center = text_center(&shapes, "В обе стороны");
        let outcome = click_panel(&ctx, bidir_center, viewport, &mut state);
        assert!(outcome.repaint);
        assert!(state.path_templates[1].bidirectional);
        assert!(!state.path_templates[0].bidirectional);
        assert!(!state.path_templates[2].bidirectional);

        // Shape combo box writes the shape into the selected template.
        let (_, shapes) = panel_frame(&ctx, viewport, &mut state);
        let shape_combo = text_center(&shapes, "Гибкая");
        let outcome = click_panel(&ctx, shape_combo, viewport, &mut state);
        assert!(
            !outcome.repaint,
            "opening the combo must not mutate the template"
        );
        let (_, shapes) = panel_frame(&ctx, viewport, &mut state);
        let angular_center = text_center(&shapes, "Угловая");
        let outcome = click_panel(&ctx, angular_center, viewport, &mut state);
        assert!(outcome.repaint);
        assert_eq!(state.path_templates[1].shape, PathShape::Angular);
        assert_eq!(state.path_templates[0].shape, PathShape::Curved);
        assert_eq!(state.path_templates[2].shape, PathShape::Angular);

        // Routing combo box writes routing into the selected template.
        let (_, shapes) = panel_frame(&ctx, viewport, &mut state);
        let routing_combo = text_center(&shapes, "По картинке");
        let outcome = click_panel(&ctx, routing_combo, viewport, &mut state);
        assert!(!outcome.repaint);
        let (_, shapes) = panel_frame(&ctx, viewport, &mut state);
        let around_center = text_center(&shapes, "В обход");
        let outcome = click_panel(&ctx, around_center, viewport, &mut state);
        assert!(outcome.repaint);
        assert_eq!(state.path_templates[1].routing, PathRouting::Around);
        assert_eq!(state.path_templates[0].routing, PathRouting::Over);
        assert_eq!(state.path_templates[2].routing, PathRouting::Over);

        // Switching templates keeps each template's edited parameters in state.
        let (_, shapes) = panel_frame(&ctx, viewport, &mut state);
        let secret_center = text_center(&shapes, "Тайная тропа");
        let outcome = click_panel(&ctx, secret_center, viewport, &mut state);
        assert!(outcome.repaint);
        assert_eq!(state.selected_path_template, 2);
        assert_eq!(
            *state.active_path_template(),
            default_path_templates()[2],
            "third template keeps its built-in defaults"
        );
        let (_, shapes) = panel_frame(&ctx, viewport, &mut state);
        let road_center = text_center(&shapes, "Дорога");
        let outcome = click_panel(&ctx, road_center, viewport, &mut state);
        assert!(outcome.repaint);
        assert_eq!(state.selected_path_template, 0);
        assert_eq!(*state.active_path_template(), PathTemplate::default());
        let (_, shapes) = panel_frame(&ctx, viewport, &mut state);
        let trail_center = text_center(&shapes, "Тропа");
        let outcome = click_panel(&ctx, trail_center, viewport, &mut state);
        assert!(outcome.repaint);
        assert_eq!(state.selected_path_template, 1);
        let edited = state.path_templates[1];
        assert_eq!(edited.kind, PathKind::Trail);
        assert_eq!(edited.shape, PathShape::Angular);
        assert_eq!(edited.routing, PathRouting::Around);
        assert!(edited.bidirectional);

        // active_path_template clamps an out-of-range index to the last template.
        state.selected_path_template = 99;
        assert_eq!(*state.active_path_template(), state.path_templates[2]);

        // Too-small viewport suppresses the panel entirely.
        let mut tiny = CanvasState::new();
        let tiny_viewport = Rect::from_min_size(Pos2::ZERO, vec2(239.0, 96.0));
        let (outcome, shapes) = panel_frame(&ctx, tiny_viewport, &mut tiny);
        assert_eq!(outcome, InputOutcome::default());
        assert!(
            text_positions(&shapes)
                .iter()
                .all(|(text, _, _)| !PATH_TEMPLATE_NAMES.contains(&text.as_str())),
            "panel must not render in a viewport below 240x96"
        );
        assert_eq!(tiny.path_templates, default_path_templates());
        assert_eq!(tiny.selected_path_template, 0);
    }

    // ------------------------------------------------------------------
    // Критерий 2: перетаскивание якорей в V и P
    // ------------------------------------------------------------------

    #[test]
    fn anchor_drag_v_mode_updates_uv_live_paths_history_and_undo_redo() {
        let pin_a = AnchorId::from("pin-a");
        let loc_a = LocationId::from("loc-a");
        let way_curved = PathId::from("way-curved");
        let mut tab = input_tab();
        let mut state = CanvasState::new();
        let geometry_before = path_geometry(&tab.project, project_path(&tab.project, &way_curved))
            .expect("demo path geometry");
        assert_eq!(tab.tool, Tool::Select);

        // Press on an anchor starts an anchor drag transaction; the cursor moves it live.
        let outcome = press_world(&mut tab, &mut state, [60.0, 40.0], SelectModifiers::NONE);
        assert!(outcome.repaint);
        assert_eq!(tab.selection, Selection::Anchor(pin_a.clone()));
        let session = tab.drag.clone().expect("anchor drag session");
        assert!(matches!(
            &session.kind,
            DragKind::Anchor { anchor_id, location_id }
                if anchor_id == &pin_a && location_id == &loc_a
        ));
        assert_close(session.start_u, 0.2, 1e-5);
        assert_close(session.start_v, 0.2, 1e-5);
        assert_eq!((session.dx, session.dy), (0.0, 0.0));
        assert!(!session.moved);
        assert!(matches!(
            state.capture,
            Some(PointerCapture::Drag { started: false, .. })
        ));
        assert!(tab.history.in_transaction());

        let outcome = drag_world(&mut tab, &mut state, [150.0, 90.0], SelectModifiers::NONE);
        assert!(outcome.repaint);
        {
            let anchor = anchor_of(&tab.project, &loc_a, &pin_a);
            assert_close(anchor.u, 0.5, 1e-5);
            assert_close(anchor.v, 0.45, 1e-5);
        }
        let world = anchor_world_pos_by_id(&tab.project, &pin_a).expect("pin-a world");
        assert_close(world[0], 150.0, 1e-4);
        assert_close(world[1], 90.0, 1e-4);
        let geometry_mid =
            path_geometry(&tab.project, project_path(&tab.project, &way_curved)).expect("geometry");
        assert_close(geometry_mid.start[0], 150.0, 1e-3);
        assert_close(geometry_mid.start[1], 90.0, 1e-3);
        assert_close(geometry_mid.target[0], 850.0, 1e-3);
        assert_close(geometry_mid.target[1], 140.0, 1e-3);
        assert!((geometry_mid.start[0] - geometry_before.start[0]).abs() > 1.0);

        // Second drag event uses the total delta from pointer-down (no drift).
        drag_world(&mut tab, &mut state, [120.0, 70.0], SelectModifiers::NONE);
        {
            let anchor = anchor_of(&tab.project, &loc_a, &pin_a);
            assert_close(anchor.u, 0.4, 1e-5);
            assert_close(anchor.v, 0.35, 1e-5);
        }
        let session = tab.drag.clone().expect("active drag");
        assert_eq!((session.dx, session.dy), (60.0, 30.0));
        assert!(session.moved);
        assert_eq!(tab.history.undo_len(), 0);

        let outcome = release_world(&mut tab, &mut state, [120.0, 70.0], SelectModifiers::NONE);
        assert!(outcome.repaint);
        assert!(tab.drag.is_none());
        assert!(state.capture.is_none());
        assert!(!tab.history.in_transaction());
        assert_eq!(tab.history.undo_len(), 1);

        // Undo and Redo restore both the anchor and the dependent path geometry.
        assert!(tab.undo());
        assert_close(anchor_of(&tab.project, &loc_a, &pin_a).u, 0.2, 1e-5);
        let geometry_undo =
            path_geometry(&tab.project, project_path(&tab.project, &way_curved)).expect("geometry");
        assert_close(geometry_undo.start[0], 60.0, 1e-3);
        assert_close(geometry_undo.start[1], 40.0, 1e-3);
        assert_eq!(tab.history.undo_len(), 0);
        assert_eq!(tab.history.redo_len(), 1);
        assert!(tab.redo());
        {
            let anchor = anchor_of(&tab.project, &loc_a, &pin_a);
            assert_close(anchor.u, 0.4, 1e-5);
            assert_close(anchor.v, 0.35, 1e-5);
        }
        let geometry_redo =
            path_geometry(&tab.project, project_path(&tab.project, &way_curved)).expect("geometry");
        assert_close(geometry_redo.start[0], 120.0, 1e-3);
        assert_close(geometry_redo.start[1], 70.0, 1e-3);
        assert_eq!(tab.history.undo_len(), 1);

        // Clamp: dragging far outside the image clamps (u, v) to 0..=1 on both sides.
        press_world(&mut tab, &mut state, [120.0, 70.0], SelectModifiers::NONE);
        drag_world(
            &mut tab,
            &mut state,
            [-500.0, -400.0],
            SelectModifiers::NONE,
        );
        {
            let anchor = anchor_of(&tab.project, &loc_a, &pin_a);
            assert_eq!((anchor.u, anchor.v), (0.0, 0.0));
        }
        let geometry_zero =
            path_geometry(&tab.project, project_path(&tab.project, &way_curved)).expect("geometry");
        assert_close(geometry_zero.start[0], 0.0, 1e-3);
        assert_close(geometry_zero.start[1], 0.0, 1e-3);
        drag_world(&mut tab, &mut state, [800.0, 600.0], SelectModifiers::NONE);
        {
            let anchor = anchor_of(&tab.project, &loc_a, &pin_a);
            assert_eq!((anchor.u, anchor.v), (1.0, 1.0));
        }
        let geometry_one =
            path_geometry(&tab.project, project_path(&tab.project, &way_curved)).expect("geometry");
        assert_close(geometry_one.start[0], 300.0, 1e-3);
        assert_close(geometry_one.start[1], 200.0, 1e-3);
        release_world(&mut tab, &mut state, [800.0, 600.0], SelectModifiers::NONE);
        assert_eq!(tab.history.undo_len(), 2);
        assert!(tab.undo());
        {
            let anchor = anchor_of(&tab.project, &loc_a, &pin_a);
            assert_close(anchor.u, 0.4, 1e-5);
            assert_close(anchor.v, 0.35, 1e-5);
        }

        // Esc cancels an active anchor drag: project returns to the pointer-down snapshot.
        let before_cancel = tab.project.clone();
        let undo_before_cancel = tab.history.undo_len();
        press_world(&mut tab, &mut state, [120.0, 70.0], SelectModifiers::NONE);
        drag_world(&mut tab, &mut state, [220.0, 150.0], SelectModifiers::NONE);
        assert_close(anchor_of(&tab.project, &loc_a, &pin_a).u, 0.733_333_3, 1e-4);
        let outcome = key_input(&mut tab, &mut state, Key::Escape);
        assert!(outcome.repaint);
        assert!(state.capture.is_none());
        assert!(tab.drag.is_none());
        assert!(!tab.history.in_transaction());
        assert_eq!(tab.project, before_cancel);
        assert_eq!(tab.history.undo_len(), undo_before_cancel);
        {
            let anchor = anchor_of(&tab.project, &loc_a, &pin_a);
            assert_close(anchor.u, 0.4, 1e-5);
            assert_close(anchor.v, 0.35, 1e-5);
        }

        // Both paths ending at pin-d update live during the same drag: way-flex and
        // way-angular both terminate at the dragged anchor.
        let pin_d = AnchorId::from("pin-d");
        let way_flex = PathId::from("way-flex");
        let way_angular = PathId::from("way-angular");
        let mut tab = input_tab();
        let mut state = CanvasState::new();
        press_world(&mut tab, &mut state, [760.0, 180.0], SelectModifiers::NONE);
        assert!(matches!(
            tab.drag.as_ref().map(|session| &session.kind),
            Some(DragKind::Anchor { anchor_id, .. }) if anchor_id == &pin_d
        ));
        drag_world(&mut tab, &mut state, [790.0, 120.0], SelectModifiers::NONE);
        {
            let loc_b = LocationId::from("loc-b");
            let anchor = anchor_of(&tab.project, &loc_b, &pin_d);
            assert_close(anchor.u, 0.3, 1e-5);
            assert_close(anchor.v, 0.4, 1e-5);
        }
        let flex = path_geometry(&tab.project, project_path(&tab.project, &way_flex))
            .expect("flex geometry");
        assert_close(flex.target[0], 790.0, 1e-3);
        assert_close(flex.target[1], 120.0, 1e-3);
        let angular = path_geometry(&tab.project, project_path(&tab.project, &way_angular))
            .expect("angular geometry");
        assert_close(angular.target[0], 790.0, 1e-3);
        assert_close(angular.target[1], 120.0, 1e-3);
        release_world(&mut tab, &mut state, [790.0, 120.0], SelectModifiers::NONE);
        assert_eq!(tab.history.undo_len(), 1);
    }

    #[test]
    fn anchor_drag_threshold_click_without_drag_and_point_tool() {
        let pin_b = AnchorId::from("pin-b");
        let loc_a = LocationId::from("loc-a");
        let mut tab = input_tab();
        let mut state = CanvasState::new();
        // Plain click without drag selects the anchor only.
        let outcome = click_world(&mut tab, &mut state, [270.0, 100.0], SelectModifiers::NONE);
        assert!(outcome.repaint);
        assert_eq!(tab.selection, Selection::Anchor(pin_b.clone()));
        assert!(tab.drag.is_none());
        assert!(state.capture.is_none());
        assert_eq!(tab.history.undo_len(), 0);
        {
            let anchor = anchor_of(&tab.project, &loc_a, &pin_b);
            assert_close(anchor.u, 0.9, 1e-5);
            assert_close(anchor.v, 0.5, 1e-5);
        }
        // Movement under 3 screen px does not move the anchor and records no history.
        press_world(&mut tab, &mut state, [270.0, 100.0], SelectModifiers::NONE);
        drag_world(&mut tab, &mut state, [272.0, 101.0], SelectModifiers::NONE);
        let session = tab.drag.clone().expect("session");
        assert!(!session.moved);
        assert_eq!((session.dx, session.dy), (0.0, 0.0));
        assert_close(anchor_of(&tab.project, &loc_a, &pin_b).u, 0.9, 1e-5);
        release_world(&mut tab, &mut state, [272.0, 101.0], SelectModifiers::NONE);
        assert!(tab.drag.is_none());
        assert_eq!(tab.history.undo_len(), 0);
        // Crossing the threshold (4 px) moves it immediately.
        press_world(&mut tab, &mut state, [270.0, 100.0], SelectModifiers::NONE);
        drag_world(&mut tab, &mut state, [274.0, 100.0], SelectModifiers::NONE);
        let session = tab.drag.clone().expect("session");
        assert!(session.moved);
        assert_close(
            anchor_of(&tab.project, &loc_a, &pin_b).u,
            0.9 + 4.0 / 300.0,
            1e-4,
        );
        release_world(&mut tab, &mut state, [274.0, 100.0], SelectModifiers::NONE);
        assert_eq!(tab.history.undo_len(), 1);
        assert_eq!(tab.tool, Tool::Select);

        // Tool P: pressing an existing anchor starts the same anchor drag instead of adding.
        let mut tab = input_tab();
        let mut state = CanvasState::new();
        key_input(&mut tab, &mut state, Key::P);
        assert_eq!(tab.tool, Tool::Point);
        let anchors_before = tab.project.locations[0].anchors.len();
        press_world(&mut tab, &mut state, [270.0, 100.0], SelectModifiers::NONE);
        assert_eq!(tab.selection, Selection::Anchor(pin_b.clone()));
        assert!(matches!(
            tab.drag.as_ref().map(|session| &session.kind),
            Some(DragKind::Anchor { anchor_id, location_id })
                if anchor_id == &pin_b && location_id == &loc_a
        ));
        assert!(matches!(
            state.capture,
            Some(PointerCapture::Drag { started: false, .. })
        ));
        drag_world(&mut tab, &mut state, [180.0, 160.0], SelectModifiers::NONE);
        {
            let anchor = anchor_of(&tab.project, &loc_a, &pin_b);
            assert_close(anchor.u, 0.6, 1e-5);
            assert_close(anchor.v, 0.8, 1e-5);
        }
        assert_eq!(tab.project.locations[0].anchors.len(), anchors_before);
        release_world(&mut tab, &mut state, [180.0, 160.0], SelectModifiers::NONE);
        assert_eq!(tab.history.undo_len(), 1);
        assert_eq!(
            tab.tool,
            Tool::Point,
            "P stays active after dragging an anchor"
        );
        assert!(tab.inline_edit.is_none());

        // Click on an existing anchor in P selects it without adding an anchor or moving.
        let outcome = click_world(&mut tab, &mut state, [180.0, 160.0], SelectModifiers::NONE);
        assert!(outcome.repaint);
        assert_eq!(tab.selection, Selection::Anchor(pin_b.clone()));
        assert_eq!(tab.project.locations[0].anchors.len(), anchors_before);
        assert_eq!(tab.history.undo_len(), 1);
        assert!(tab.drag.is_none());

        // Empty image click in P still places a new anchor at the clamped image position.
        hover_world(&mut tab, &mut state, [150.0, 180.0]);
        let ghost = state.ghost.clone().expect("ghost over empty image area");
        assert_eq!(ghost.location_id, loc_a);
        let outcome = click_world(&mut tab, &mut state, [150.0, 180.0], SelectModifiers::NONE);
        assert!(outcome.repaint);
        assert_eq!(
            outcome.toast.expect("anchor toast").message,
            "Точка привязана к картинке"
        );
        assert_eq!(tab.project.locations[0].anchors.len(), anchors_before + 1);
        assert_eq!(tab.tool, Tool::Point);
        let added = tab.project.locations[0].anchors.last().expect("new anchor");
        assert_close(added.u, 0.5, 1e-4);
        assert_close(added.v, 0.9, 1e-4);
        assert_eq!(tab.history.undo_len(), 2);
    }

    #[test]
    fn anchor_drag_blocked_for_locked_hidden_and_group_locked() {
        let pin_a = AnchorId::from("pin-a");
        let pin_b = AnchorId::from("pin-b");
        let loc_a = LocationId::from("loc-a");

        // Locked location: V drag rejected, anchor remains selectable for unlocking.
        let mut tab = input_tab();
        tab.project.locations[0].locked = true;
        let mut state = CanvasState::new();
        let outcome = press_world(&mut tab, &mut state, [60.0, 40.0], SelectModifiers::NONE);
        assert!(outcome.repaint);
        assert_eq!(tab.selection, Selection::Anchor(pin_a.clone()));
        assert!(tab.drag.is_none());
        assert!(state.capture.is_none());
        assert!(!tab.history.in_transaction());
        drag_world(&mut tab, &mut state, [150.0, 90.0], SelectModifiers::NONE);
        {
            let anchor = anchor_of(&tab.project, &loc_a, &pin_a);
            assert_close(anchor.u, 0.2, 1e-5);
            assert_close(anchor.v, 0.2, 1e-5);
        }
        release_world(&mut tab, &mut state, [150.0, 90.0], SelectModifiers::NONE);
        assert_eq!(tab.history.undo_len(), 0);
        assert!(!actions::begin_drag(
            &mut tab,
            DragKind::Anchor {
                anchor_id: pin_a.clone(),
                location_id: loc_a.clone(),
            }
        ));

        // P tool on locked location: no ghost over image and no new anchors.
        key_input(&mut tab, &mut state, Key::P);
        let anchors_before = tab.project.locations[0].anchors.len();
        hover_world(&mut tab, &mut state, [150.0, 180.0]);
        assert_eq!(
            state.ghost, None,
            "locked location must not accept new anchors"
        );
        let outcome = click_world(&mut tab, &mut state, [150.0, 180.0], SelectModifiers::NONE);
        assert!(!outcome.repaint);
        assert_eq!(tab.project.locations[0].anchors.len(), anchors_before);
        press_world(&mut tab, &mut state, [60.0, 40.0], SelectModifiers::NONE);
        assert_eq!(tab.selection, Selection::Anchor(pin_a.clone()));
        assert!(tab.drag.is_none());
        release_world(&mut tab, &mut state, [60.0, 40.0], SelectModifiers::NONE);

        // Lock inherited from the group blocks anchor drag as well.
        let mut tab = input_tab();
        tab.project.groups[0].locked = true;
        let mut state = CanvasState::new();
        press_world(&mut tab, &mut state, [60.0, 40.0], SelectModifiers::NONE);
        assert!(tab.drag.is_none());
        assert!(state.capture.is_none());
        drag_world(&mut tab, &mut state, [150.0, 90.0], SelectModifiers::NONE);
        assert_close(anchor_of(&tab.project, &loc_a, &pin_a).u, 0.2, 1e-5);
        release_world(&mut tab, &mut state, [150.0, 90.0], SelectModifiers::NONE);
        assert_eq!(tab.history.undo_len(), 0);

        // Hidden location: normal hit-test skips its anchors; ghost mode exposes them
        // for selection but still forbids moving.
        let mut project = demo_project();
        project.locations[0].hidden = true;
        let mut tab = menu_tab(project);
        let mut state = CanvasState::new();
        assert!(hit_test_anchor_with_hidden(&tab.project, [270.0, 100.0], false).is_none());
        assert_eq!(
            hit_test_anchor_with_hidden(&tab.project, [270.0, 100.0], true),
            Some((pin_b.clone(), loc_a.clone()))
        );
        hover_world(&mut tab, &mut state, [270.0, 100.0]);
        assert_eq!(state.hover.anchor, None);
        press_world(&mut tab, &mut state, [270.0, 100.0], SelectModifiers::NONE);
        assert!(tab.drag.is_none());
        release_world(&mut tab, &mut state, [270.0, 100.0], SelectModifiers::NONE);
        assert_ne!(tab.selection, Selection::Anchor(pin_b.clone()));

        state.show_hidden = true;
        hover_world(&mut tab, &mut state, [270.0, 100.0]);
        assert_eq!(state.hover.anchor, Some(pin_b.clone()));
        press_world(&mut tab, &mut state, [270.0, 100.0], SelectModifiers::NONE);
        assert_eq!(tab.selection, Selection::Anchor(pin_b.clone()));
        assert!(
            tab.drag.is_none(),
            "hidden anchor cannot be dragged even in ghost mode"
        );
        assert!(state.capture.is_none());
        drag_world(&mut tab, &mut state, [180.0, 160.0], SelectModifiers::NONE);
        {
            let anchor = anchor_of(&tab.project, &loc_a, &pin_b);
            assert_close(anchor.u, 0.9, 1e-5);
            assert_close(anchor.v, 0.5, 1e-5);
        }
        release_world(&mut tab, &mut state, [180.0, 160.0], SelectModifiers::NONE);
        assert_eq!(tab.history.undo_len(), 0);
        // P tool on hidden location: no ghost and no new anchor even in ghost mode.
        key_input(&mut tab, &mut state, Key::P);
        hover_world(&mut tab, &mut state, [150.0, 180.0]);
        assert_eq!(state.ghost, None);
        let anchors_before = tab.project.locations[0].anchors.len();
        click_world(&mut tab, &mut state, [150.0, 180.0], SelectModifiers::NONE);
        assert_eq!(tab.project.locations[0].anchors.len(), anchors_before);

        // Hidden inherited from the group also hides anchors.
        let mut tab = input_tab();
        tab.project.groups[0].hidden = true;
        let mut state = CanvasState::new();
        assert!(hit_test_anchor_with_hidden(&tab.project, [270.0, 100.0], false).is_none());
        assert!(hit_test_anchor_with_hidden(&tab.project, [270.0, 100.0], true).is_some());
        press_world(&mut tab, &mut state, [270.0, 100.0], SelectModifiers::NONE);
        assert!(tab.drag.is_none());
        release_world(&mut tab, &mut state, [270.0, 100.0], SelectModifiers::NONE);
        assert_eq!(tab.history.undo_len(), 0);
    }

    #[test]
    fn clipboard_duplicate_search_hotkeys_and_outcome_merge_flags() {
        let mut tab = input_tab();
        let mut state = CanvasState::new();
        let before = tab.project.clone();
        for (key, expected) in [
            (CanvasKey::ctrl(Key::C), [true, false, false, false]),
            (CanvasKey::ctrl(Key::V), [false, true, false, false]),
            (CanvasKey::ctrl(Key::D), [false, false, true, false]),
            (CanvasKey::ctrl(Key::F), [false, false, false, true]),
        ] {
            let outcome = key_with_input(&mut tab, &mut state, key);
            assert_eq!(
                [
                    outcome.copy_requested,
                    outcome.paste_requested,
                    outcome.duplicate_requested,
                    outcome.search_requested,
                ],
                expected,
                "{key:?}"
            );
            assert!(!outcome.repaint, "{key:?}");
            assert!(!outcome.save_requested && !outcome.open_requested);
            assert!(!outcome.add_image_requested && !outcome.reveal_inspector);
            assert!(outcome.toast.is_none());
            assert_eq!(tab.project, before);
            assert_eq!(tab.history.undo_len(), 0);
        }
        // Shift variants do not trigger clipboard/search intents.
        for key in [
            CanvasKey::ctrl_shift(Key::C),
            CanvasKey::ctrl_shift(Key::V),
            CanvasKey::ctrl_shift(Key::D),
            CanvasKey::ctrl_shift(Key::F),
        ] {
            let outcome = key_with_input(&mut tab, &mut state, key);
            assert_eq!(outcome, InputOutcome::default(), "{key:?}");
        }
        // Alt-modified and captured keyboard input ignore them as well.
        let alt_c = CanvasKey {
            key: Key::C,
            ctrl: true,
            shift: false,
            alt: true,
        };
        assert_eq!(
            key_with_input(&mut tab, &mut state, alt_c),
            InputOutcome::default()
        );
        let captured = CanvasInput {
            keys: vec![
                CanvasKey::ctrl(Key::C),
                CanvasKey::ctrl(Key::V),
                CanvasKey::ctrl(Key::D),
                CanvasKey::ctrl(Key::F),
            ],
            keyboard_captured: true,
            ..CanvasInput::default()
        };
        assert_eq!(
            handle_canvas_input(&mut tab, &mut state, input_viewport(), &captured),
            InputOutcome::default()
        );
        // InputOutcome::merge ORs every new flag and keeps the latest toast.
        let mut base = InputOutcome {
            copy_requested: true,
            paste_requested: true,
            toast: Some(Toast::info("one")),
            ..InputOutcome::default()
        };
        let other = InputOutcome {
            duplicate_requested: true,
            search_requested: true,
            save_requested: true,
            toast: Some(Toast::success("two")),
            ..InputOutcome::default()
        };
        base.merge(other);
        assert!(base.copy_requested);
        assert!(base.paste_requested);
        assert!(base.duplicate_requested);
        assert!(base.search_requested);
        assert!(base.save_requested);
        assert_eq!(
            base.toast.as_ref().map(|toast| toast.message.as_str()),
            Some("two")
        );
    }

    fn hidden_project() -> Project {
        let mut project = demo_project();
        let asset = project.locations[0].image.clone();
        project.locations.push(Location {
            id: LocationId::from("loc-c"),
            title: "Скрытая обсерватория".to_owned(),
            description: "Скрытая локация.".to_owned(),
            image: asset,
            x: 1100.0,
            y: 400.0,
            width: 200.0,
            aspect: 1.0,
            anchors: vec![Anchor {
                id: AnchorId::from("pin-e"),
                name: "Вход".to_owned(),
                u: 0.5,
                v: 0.5,
                size: None,
            }],
            z_index: 1,
            group_id: None,
            hidden: true,
            locked: false,
        });
        project.paths.push(Path {
            id: PathId::from("way-extra"),
            from: AnchorId::from("pin-c"),
            to: AnchorId::from("pin-e"),
            name: "Скрытый путь".to_owned(),
            duration: "1 час".to_owned(),
            travel_hours: 1.0,
            kind: PathKind::Trail,
            shape: PathShape::Curved,
            routing: PathRouting::Over,
            bidirectional: false,
            bend: 0.0,
            waypoints: Vec::new(),
            description: String::new(),
            z_index: DEFAULT_PATH_Z,
            hidden: false,
            locked: false,
        });
        project.notes[1].hidden = true;
        project
            .paths
            .iter_mut()
            .find(|path| path.id == PathId::from("way-around"))
            .expect("way-around")
            .hidden = true;
        project
    }

    /// Effective opacity of a painted text galley: egui's `multiply_opacity` scales
    /// every vertex color (including alpha), so the max alpha/255 reflects it.
    fn text_opacity(shapes: &[ClippedShape], label: &str) -> Option<f32> {
        let mut opacity = None;
        for clipped in shapes {
            visit_shapes(&clipped.shape, &mut |shape| {
                if let egui::Shape::Text(text) = shape
                    && text.galley.text() == label
                {
                    let mut max_alpha = 0u8;
                    for placed in &text.galley.rows {
                        for vertex in &placed.row.visuals.mesh.vertices {
                            max_alpha = max_alpha.max(vertex.color.a());
                        }
                    }
                    opacity = Some(max_alpha as f32 / 255.0);
                }
            });
        }
        opacity
    }

    // ------------------------------------------------------------------
    // Критерий 5: скрытие и ghost-режим «Показать скрытые»
    // ------------------------------------------------------------------

    #[test]
    fn hidden_objects_are_skipped_normally_and_shown_selectable_in_ghost_mode() {
        let ctx = headless_ctx();
        let viewport = input_viewport();
        let project = hidden_project();
        let overlay = CanvasOverlay::new();
        assert!(!CanvasState::new().show_hidden);
        let assets = AssetStore::default();
        let render_state = CanvasRenderState::new(
            &project,
            &assets,
            Camera::default(),
            TabId::new(1),
            &overlay,
        );
        assert!(!render_state.show_hidden);
        assert!(render_state.with_show_hidden(true).show_hidden);
        let loc_c = LocationId::from("loc-c");
        let note_2 = NoteId::from("note-2");
        let way_around = PathId::from("way-around");
        let way_extra = PathId::from("way-extra");
        let pin_e = AnchorId::from("pin-e");

        // Normal mode: hidden objects are not painted and do not appear in frame info.
        let (normal_info, normal_shapes) = frame_shapes(&ctx, viewport, &project, false, &overlay);
        assert_eq!(normal_info.locations_drawn, 2);
        assert_eq!(normal_info.notes_drawn, 1);
        assert_eq!(normal_info.paths_drawn, 3);
        assert_eq!(normal_info.labels_drawn, 3);
        assert_eq!(normal_info.anchors_drawn, 4);
        assert_eq!(normal_info.paint_order.len(), 6);
        for hidden in [
            CanvasObjectId::Location(loc_c.clone()),
            CanvasObjectId::Note(note_2.clone()),
            CanvasObjectId::Path(way_around.clone()),
            CanvasObjectId::Path(way_extra.clone()),
        ] {
            assert!(
                !normal_info.paint_order.contains(&hidden),
                "normal frame must skip {hidden:?}"
            );
        }
        let normal_texts: Vec<String> = text_positions(&normal_shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        for hidden_text in ["Тайна обсерватории", "Скрытая обсерватория", "Скрытый путь"]
        {
            assert!(
                !normal_texts.iter().any(|text| text == hidden_text),
                "normal frame must not paint hidden text {hidden_text:?}"
            );
        }

        // Ghost mode: hidden objects are painted semi-transparently and counted.
        let (ghost_info, ghost_shapes) = frame_shapes(&ctx, viewport, &project, true, &overlay);
        assert_eq!(ghost_info.locations_drawn, 3);
        assert_eq!(ghost_info.notes_drawn, 2);
        assert_eq!(ghost_info.paths_drawn, 5);
        assert_eq!(ghost_info.labels_drawn, 5);
        assert_eq!(ghost_info.anchors_drawn, 5);
        assert_eq!(ghost_info.paint_order.len(), 10);
        for hidden in [
            CanvasObjectId::Location(loc_c.clone()),
            CanvasObjectId::Note(note_2.clone()),
            CanvasObjectId::Path(way_around.clone()),
            CanvasObjectId::Path(way_extra.clone()),
        ] {
            assert!(
                ghost_info.paint_order.contains(&hidden),
                "ghost frame must include {hidden:?}"
            );
        }
        let ghost_texts: Vec<String> = text_positions(&ghost_shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        for hidden_text in ["Тайна обсерватории", "Скрытая обсерватория", "Скрытый путь"]
        {
            assert!(
                ghost_texts.iter().any(|text| text == hidden_text),
                "ghost frame must paint hidden text {hidden_text:?}"
            );
        }
        let note_opacity = text_opacity(&ghost_shapes, "Тайна обсерватории")
            .expect("hidden note title in ghost frame");
        assert_close(note_opacity, 0.4, 1e-3);
        let visible_opacity = text_opacity(&ghost_shapes, "Слух из таверны")
            .expect("visible note title in ghost frame");
        assert_close(visible_opacity, 1.0, 1e-3);
        assert!(ghost_shapes.len() > normal_shapes.len());

        // Direct hit-test API: hidden targets only appear with include_hidden=true.
        let note_point = [550.0, 400.0];
        let hidden_note_hit = hit_test_with_labels_note_heights_and_hidden(
            &project,
            note_point,
            None,
            None,
            &[],
            None,
            false,
        );
        assert!(
            !matches!(hidden_note_hit, Some(HitTarget::Note { ref note_id }) if note_id == &note_2),
            "hidden note must not be hit normally: {hidden_note_hit:?}"
        );
        let ghost_note_hit = hit_test_with_labels_note_heights_and_hidden(
            &project,
            note_point,
            None,
            None,
            &[],
            None,
            true,
        );
        assert!(
            matches!(ghost_note_hit, Some(HitTarget::Note { ref note_id }) if note_id == &note_2),
            "hidden note must be hittable in ghost mode: {ghost_note_hit:?}"
        );
        let around_mid = path_midpoint(&project, &way_around);
        let hidden_path_hit = hit_test_with_labels_note_heights_and_hidden(
            &project,
            around_mid,
            None,
            None,
            &[],
            None,
            false,
        );
        assert!(
            !matches!(hidden_path_hit, Some(HitTarget::Path { ref path_id }) | Some(HitTarget::PathLabel { ref path_id }) if path_id == &way_around),
            "hidden path must not be hit normally: {hidden_path_hit:?}"
        );
        let ghost_path_hit = hit_test_with_labels_note_heights_and_hidden(
            &project,
            around_mid,
            None,
            None,
            &[],
            None,
            true,
        );
        assert!(
            matches!(ghost_path_hit, Some(HitTarget::Path { ref path_id }) | Some(HitTarget::PathLabel { ref path_id }) if path_id == &way_around),
            "hidden path must be hittable in ghost mode: {ghost_path_hit:?}"
        );
        let loc_point = [1270.0, 570.0];
        let hidden_loc_hit = hit_test_with_labels_note_heights_and_hidden(
            &project,
            loc_point,
            None,
            None,
            &[],
            None,
            false,
        );
        assert!(
            !matches!(hidden_loc_hit, Some(HitTarget::Location { ref location_id }) if location_id == &loc_c),
            "hidden location must not be hit normally: {hidden_loc_hit:?}"
        );
        let ghost_loc_hit = hit_test_with_labels_note_heights_and_hidden(
            &project,
            loc_point,
            None,
            None,
            &[],
            None,
            true,
        );
        assert!(
            matches!(ghost_loc_hit, Some(HitTarget::Location { ref location_id }) if location_id == &loc_c),
            "hidden location must be hittable in ghost mode: {ghost_loc_hit:?}"
        );
        assert!(hit_test_anchor_with_hidden(&project, [1200.0, 500.0], false).is_none());
        assert_eq!(
            hit_test_anchor_with_hidden(&project, [1200.0, 500.0], true),
            Some((pin_e.clone(), loc_c.clone()))
        );

        // Selection in normal mode skips hidden note/path/location; ghost mode selects them.
        let mut tab = menu_tab(project.clone());
        let mut state = CanvasState::new();
        hover_world(&mut tab, &mut state, note_point);
        assert_eq!(state.hover.note, None);
        click_world(&mut tab, &mut state, note_point, SelectModifiers::NONE);
        release_world(&mut tab, &mut state, note_point, SelectModifiers::NONE);
        assert_ne!(tab.selection, Selection::Note(note_2.clone()));
        hover_world(&mut tab, &mut state, around_mid);
        assert_ne!(state.hover.path, Some(way_around.clone()));
        click_world(&mut tab, &mut state, loc_point, SelectModifiers::NONE);
        release_world(&mut tab, &mut state, loc_point, SelectModifiers::NONE);
        assert_ne!(tab.selection, Selection::Location(loc_c.clone()));

        state.show_hidden = true;
        click_world(&mut tab, &mut state, note_point, SelectModifiers::NONE);
        release_world(&mut tab, &mut state, note_point, SelectModifiers::NONE);
        assert_eq!(tab.selection, Selection::Note(note_2.clone()));
        click_world(&mut tab, &mut state, loc_point, SelectModifiers::NONE);
        release_world(&mut tab, &mut state, loc_point, SelectModifiers::NONE);
        assert_eq!(tab.selection, Selection::Location(loc_c.clone()));
        hover_world(&mut tab, &mut state, around_mid);
        assert_eq!(state.hover.path, Some(way_around.clone()));
        click_world(&mut tab, &mut state, around_mid, SelectModifiers::NONE);
        release_world(&mut tab, &mut state, around_mid, SelectModifiers::NONE);
        assert_eq!(tab.selection, Selection::Path(way_around.clone()));
        hover_world(&mut tab, &mut state, [1200.0, 500.0]);
        assert_eq!(state.hover.anchor, Some(pin_e.clone()));

        // Marquee helper excludes hidden blocks by default and includes them with include_hidden.
        let all_rect = WorldRect::new(-10.0, -10.0, 1400.0, 850.0);
        let normal_blocks =
            blocks_in_marquee_with_note_heights_and_hidden(&project, all_rect, None, false);
        let ghost_blocks =
            blocks_in_marquee_with_note_heights_and_hidden(&project, all_rect, None, true);
        assert_eq!(blocks_in_marquee(&project, all_rect), normal_blocks);
        for hidden in [
            BlockRef::Location(loc_c.clone()),
            BlockRef::Note(note_2.clone()),
        ] {
            assert!(
                !normal_blocks.contains(&hidden),
                "normal marquee must skip {hidden:?}"
            );
            assert!(
                ghost_blocks.contains(&hidden),
                "ghost marquee must include {hidden:?}"
            );
        }
        for visible in [
            BlockRef::Location(LocationId::from("loc-a")),
            BlockRef::Location(LocationId::from("loc-b")),
            BlockRef::Note(NoteId::from("note-1")),
        ] {
            assert!(normal_blocks.contains(&visible));
            assert!(ghost_blocks.contains(&visible));
        }
        assert_eq!(normal_blocks.len(), 3);
        assert_eq!(ghost_blocks.len(), 5);
        let hidden_area = WorldRect::new(1050.0, 340.0, 300.0, 360.0);
        assert!(
            blocks_in_marquee_with_note_heights_and_hidden(&project, hidden_area, None, false)
                .is_empty()
        );
        assert_eq!(
            blocks_in_marquee_with_note_heights_and_hidden(&project, hidden_area, None, true),
            vec![BlockRef::Location(loc_c.clone())]
        );

        // End-to-end marquee: normal mode selects nothing around hidden loc-c,
        // ghost mode selects it on release.
        let mut tab = menu_tab(project.clone());
        let mut state = CanvasState::new();
        press_world(
            &mut tab,
            &mut state,
            [1040.0, 650.0],
            SelectModifiers::SHIFT,
        );
        drag_world(
            &mut tab,
            &mut state,
            [1360.0, 380.0],
            SelectModifiers::SHIFT,
        );
        release_world(
            &mut tab,
            &mut state,
            [1360.0, 380.0],
            SelectModifiers::SHIFT,
        );
        assert!(tab.selection.blocks(&tab.project).is_empty());
        let mut state = CanvasState::new();
        state.show_hidden = true;
        press_world(
            &mut tab,
            &mut state,
            [1040.0, 650.0],
            SelectModifiers::SHIFT,
        );
        drag_world(
            &mut tab,
            &mut state,
            [1360.0, 380.0],
            SelectModifiers::SHIFT,
        );
        release_world(
            &mut tab,
            &mut state,
            [1360.0, 380.0],
            SelectModifiers::SHIFT,
        );
        assert_eq!(
            tab.selection.blocks(&tab.project),
            vec![BlockRef::Location(loc_c.clone())]
        );

        // Right-click on hidden note-2 in ghost mode opens its note menu with «Показать»;
        // normal mode falls back to the canvas menu.
        let mut tab = menu_tab(project.clone());
        let mut state = CanvasState::new();
        let pointer = screen_at(&tab, note_point);
        handle_canvas_input(
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::secondary_click(pointer, SelectModifiers::NONE),
        );
        let normal_menu = state.context_menu.clone().expect("normal canvas menu");
        assert_eq!(
            normal_menu.target,
            ContextTarget::Canvas { world: note_point }
        );
        assert!(
            normal_menu
                .items
                .iter()
                .all(|item| item.label != "Показать")
        );
        let mut state = CanvasState::new();
        state.show_hidden = true;
        handle_canvas_input(
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::secondary_click(pointer, SelectModifiers::NONE),
        );
        let ghost_menu = state.context_menu.clone().expect("ghost note menu");
        assert_eq!(ghost_menu.target, ContextTarget::Note(note_2.clone()));
        assert_eq!(
            menu_command(&ghost_menu.model(), "Показать"),
            ContextCommand::SetNoteHidden(note_2.clone(), false)
        );
        assert_eq!(
            menu_command(&ghost_menu.model(), "Заблокировать"),
            ContextCommand::SetNoteLocked(note_2.clone(), true)
        );
        key_input(&mut tab, &mut state, Key::ArrowDown);
        let outcome = key_input(&mut tab, &mut state, Key::Enter);
        assert!(outcome.repaint);
        assert!(
            !tab.project
                .notes
                .iter()
                .find(|n| n.id == note_2)
                .unwrap()
                .hidden
        );
        assert_eq!(tab.history.undo_len(), 1);
    }

    // ------------------------------------------------------------------
    // Критерий 5: замок — без ручек, перемещения, редактирования, удаления
    // ------------------------------------------------------------------

    #[test]
    fn locked_objects_have_no_handles_movement_inline_editing_or_deletion() {
        let ctx = headless_ctx();
        let viewport = input_viewport();
        let loc_a = LocationId::from("loc-a");
        let loc_b = LocationId::from("loc-b");
        let note_2 = NoteId::from("note-2");
        let way_flex = PathId::from("way-flex");
        let grp_1 = GroupId::from("grp-1");
        let resize_bg = palette::palette().resize_bg;

        // Locked location: selection works, but move/resize drags do not start.
        let mut tab = input_tab();
        tab.project
            .locations
            .iter_mut()
            .find(|location| location.id == loc_b)
            .expect("loc-b")
            .locked = true;
        let mut state = CanvasState::new();
        let outcome = click_world(&mut tab, &mut state, [990.0, 320.0], SelectModifiers::NONE);
        assert!(outcome.repaint);
        assert_eq!(tab.selection, Selection::Location(loc_b.clone()));
        assert!(tab.drag.is_none());
        press_world(&mut tab, &mut state, [990.0, 320.0], SelectModifiers::NONE);
        assert!(tab.drag.is_none());
        assert!(state.capture.is_none());
        drag_world(&mut tab, &mut state, [1040.0, 350.0], SelectModifiers::NONE);
        {
            let loc = tab
                .project
                .locations
                .iter()
                .find(|l| l.id == loc_b)
                .unwrap();
            assert_eq!((loc.x, loc.y), (700.0, 40.0));
        }
        release_world(&mut tab, &mut state, [1040.0, 350.0], SelectModifiers::NONE);
        assert_eq!(tab.history.undo_len(), 0);
        hover_world(&mut tab, &mut state, [1000.0, 240.0]);
        assert_eq!(state.hover.resize_handle, None);
        press_world(&mut tab, &mut state, [1000.0, 240.0], SelectModifiers::NONE);
        assert!(tab.drag.is_none());
        assert!(state.capture.is_none());
        drag_world(&mut tab, &mut state, [1100.0, 240.0], SelectModifiers::NONE);
        assert_eq!(
            tab.project
                .locations
                .iter()
                .find(|l| l.id == loc_b)
                .unwrap()
                .width,
            300.0
        );
        release_world(&mut tab, &mut state, [1100.0, 240.0], SelectModifiers::NONE);
        assert_eq!(tab.history.undo_len(), 0);
        assert!(!actions::begin_inline_edit(
            &mut tab,
            InlineTarget::LocationTitle(loc_b.clone())
        ));
        let title_rect = {
            let loc = tab
                .project
                .locations
                .iter()
                .find(|l| l.id == loc_b)
                .unwrap();
            crate::canvas::layout::location_title_world_rect(loc)
        };
        let title_center = [
            title_rect.x + title_rect.width * 0.5,
            title_rect.y + title_rect.height * 0.5,
        ];
        let pointer = screen_at(&tab, title_center);
        handle_canvas_input(
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::double_click(pointer, SelectModifiers::NONE),
        );
        assert!(tab.inline_edit.is_none());
        tab.selection = Selection::Location(loc_b.clone());
        let before = tab.project.clone();
        let outcome = key_input(&mut tab, &mut state, Key::Delete);
        assert_eq!(outcome, InputOutcome::default());
        assert!(state.pending_delete.is_none());
        assert_eq!(tab.project, before);
        // Rendering: locked selected location has no resize handle; unlocked has one.
        let mut overlay = CanvasOverlay::new();
        overlay.apply_selection(&Selection::Location(loc_b.clone()), &tab.project);
        overlay.show_resize_handles = true;
        let (_, locked_shapes) = frame_shapes(&ctx, viewport, &tab.project, false, &overlay);
        assert!(
            filled_rects(&locked_shapes, resize_bg).is_empty(),
            "locked location must not draw a resize handle"
        );
        let unlocked_project = demo_project();
        let mut overlay = CanvasOverlay::new();
        overlay.apply_selection(&Selection::Location(loc_b.clone()), &unlocked_project);
        overlay.show_resize_handles = true;
        let (_, unlocked_shapes) = frame_shapes(&ctx, viewport, &unlocked_project, false, &overlay);
        assert_eq!(filled_rects(&unlocked_shapes, resize_bg).len(), 1);

        // Locked note: no move/resize drag, no handle, no inline edit, no deletion.
        let mut tab = input_tab();
        tab.project
            .notes
            .iter_mut()
            .find(|note| note.id == note_2)
            .expect("note-2")
            .locked = true;
        let mut state = CanvasState::new();
        click_world(&mut tab, &mut state, [470.0, 380.0], SelectModifiers::NONE);
        assert_eq!(tab.selection, Selection::Note(note_2.clone()));
        assert!(tab.drag.is_none());
        press_world(&mut tab, &mut state, [470.0, 380.0], SelectModifiers::NONE);
        assert!(tab.drag.is_none());
        drag_world(&mut tab, &mut state, [500.0, 410.0], SelectModifiers::NONE);
        {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            assert_eq!((note.x, note.y), (420.0, 330.0));
        }
        release_world(&mut tab, &mut state, [500.0, 410.0], SelectModifiers::NONE);
        assert_eq!(tab.history.undo_len(), 0);
        let note_rect_est = {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            note_rect(note)
        };
        let handle_world = [
            note_rect_est.x + note_rect_est.width,
            note_rect_est.y + note_rect_est.height,
        ];
        hover_world(&mut tab, &mut state, handle_world);
        assert_eq!(state.hover.note_resize_handle, None);
        press_world(&mut tab, &mut state, handle_world, SelectModifiers::NONE);
        assert!(tab.drag.is_none());
        assert!(state.capture.is_none());
        drag_world(
            &mut tab,
            &mut state,
            [handle_world[0] + 40.0, handle_world[1] + 20.0],
            SelectModifiers::NONE,
        );
        {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            assert_eq!(note.width, NOTE_DEFAULT_WIDTH);
            assert_eq!(note.height, None);
        }
        release_world(
            &mut tab,
            &mut state,
            [handle_world[0] + 40.0, handle_world[1] + 20.0],
            SelectModifiers::NONE,
        );
        assert_eq!(tab.history.undo_len(), 0);
        assert!(!actions::begin_inline_edit(
            &mut tab,
            InlineTarget::NoteTitle(note_2.clone())
        ));
        let note_title_rect = {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            crate::canvas::layout::note_title_world_rect(note)
        };
        let note_title_center = [
            note_title_rect.x + note_title_rect.width * 0.5,
            note_title_rect.y + note_title_rect.height * 0.5,
        ];
        let pointer = screen_at(&tab, note_title_center);
        handle_canvas_input(
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::double_click(pointer, SelectModifiers::NONE),
        );
        assert!(tab.inline_edit.is_none());
        tab.selection = Selection::Note(note_2.clone());
        let before = tab.project.clone();
        let outcome = key_input(&mut tab, &mut state, Key::Delete);
        assert_eq!(outcome, InputOutcome::default());
        assert_eq!(tab.project, before);
        let mut overlay = CanvasOverlay::new();
        overlay.apply_selection(&Selection::Note(note_2.clone()), &tab.project);
        assert!(overlay.show_note_resize_handles);
        let (_, locked_shapes) = frame_shapes(&ctx, viewport, &tab.project, false, &overlay);
        assert!(
            filled_rects(&locked_shapes, resize_bg).is_empty(),
            "locked note must not draw a resize handle"
        );
        let unlocked_project = demo_project();
        let mut overlay = CanvasOverlay::new();
        overlay.apply_selection(&Selection::Note(note_2.clone()), &unlocked_project);
        let (_, unlocked_shapes) = frame_shapes(&ctx, viewport, &unlocked_project, false, &overlay);
        assert_eq!(filled_rects(&unlocked_shapes, resize_bg).len(), 1);

        // Locked path: no waypoint markers/drag, no inline edit, no deletion.
        let mut tab = input_tab();
        tab.project
            .paths
            .iter_mut()
            .find(|path| path.id == way_flex)
            .expect("way-flex")
            .locked = true;
        let mut state = CanvasState::new();
        tab.selection = Selection::Path(way_flex.clone());
        let a = anchor_world_pos_by_id(&tab.project, &AnchorId::from("pin-b")).expect("pin-b");
        let b = anchor_world_pos_by_id(&tab.project, &AnchorId::from("pin-d")).expect("pin-d");
        let waypoints = resolved_waypoint_positions(a, b, PathShape::Flex, &[]);
        hover_world(&mut tab, &mut state, waypoints[0]);
        assert_eq!(state.hover.waypoint, None);
        press_world(&mut tab, &mut state, waypoints[0], SelectModifiers::NONE);
        assert!(tab.drag.is_none());
        assert!(state.capture.is_none());
        drag_world(
            &mut tab,
            &mut state,
            [waypoints[0][0] + 20.0, waypoints[0][1] + 10.0],
            SelectModifiers::NONE,
        );
        assert!(project_path(&tab.project, &way_flex).waypoints.is_empty());
        release_world(
            &mut tab,
            &mut state,
            [waypoints[0][0] + 20.0, waypoints[0][1] + 10.0],
            SelectModifiers::NONE,
        );
        assert_eq!(tab.history.undo_len(), 0);
        assert!(!actions::begin_inline_edit(
            &mut tab,
            InlineTarget::PathName(way_flex.clone())
        ));
        let labels = layout_path_labels(&tab.project);
        let label = labels
            .iter()
            .find(|label| label.path_id == way_flex)
            .expect("way-flex label");
        let pointer = screen_at(&tab, label.rect.center());
        handle_canvas_input(
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::double_click(pointer, SelectModifiers::NONE),
        );
        assert!(tab.inline_edit.is_none());
        let before = tab.project.clone();
        let outcome = key_input(&mut tab, &mut state, Key::Delete);
        assert_eq!(outcome, InputOutcome::default());
        assert_eq!(tab.project, before);
        let mut overlay = CanvasOverlay::new();
        overlay.apply_selection(&Selection::Path(way_flex.clone()), &tab.project);
        let (locked_info, _) = frame_shapes(&ctx, viewport, &tab.project, false, &overlay);
        assert_eq!(locked_info.waypoints_drawn, 0);
        let unlocked_project = demo_project();
        let (unlocked_info, _) = frame_shapes(&ctx, viewport, &unlocked_project, false, &overlay);
        assert_eq!(unlocked_info.waypoints_drawn, 2);

        // Lock inherited from the group blocks moving the group, inline editing and deletion.
        let mut tab = input_tab();
        tab.project.groups[0].locked = true;
        let mut state = CanvasState::new();
        press_world(&mut tab, &mut state, [20.0, 250.0], SelectModifiers::NONE);
        assert_eq!(tab.selection, Selection::Group(grp_1.clone()));
        assert!(tab.drag.is_none());
        assert!(state.capture.is_none());
        drag_world(&mut tab, &mut state, [50.0, 270.0], SelectModifiers::NONE);
        {
            let loc = tab
                .project
                .locations
                .iter()
                .find(|l| l.id == loc_a)
                .unwrap();
            assert_eq!((loc.x, loc.y), (0.0, 0.0));
            let note = tab
                .project
                .notes
                .iter()
                .find(|n| n.id == NoteId::from("note-1"))
                .unwrap();
            assert_eq!((note.x, note.y), (30.0, 20.0));
        }
        release_world(&mut tab, &mut state, [50.0, 270.0], SelectModifiers::NONE);
        assert_eq!(tab.history.undo_len(), 0);
        assert!(!actions::begin_inline_edit(
            &mut tab,
            InlineTarget::LocationTitle(loc_a.clone())
        ));
        let loc_title_rect = {
            let loc = tab
                .project
                .locations
                .iter()
                .find(|l| l.id == loc_a)
                .unwrap();
            crate::canvas::layout::location_title_world_rect(loc)
        };
        let loc_title_center = [
            loc_title_rect.x + loc_title_rect.width * 0.5,
            loc_title_rect.y + loc_title_rect.height * 0.5,
        ];
        let pointer = screen_at(&tab, loc_title_center);
        handle_canvas_input(
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::double_click(pointer, SelectModifiers::NONE),
        );
        assert!(tab.inline_edit.is_none());
        key_input(&mut tab, &mut state, Key::Delete);
        assert!(state.pending_delete.is_none());
        assert!(
            tab.project
                .locations
                .iter()
                .any(|location| location.id == loc_a)
        );
        assert_eq!(tab.history.undo_len(), 0);
        let mut overlay = CanvasOverlay::new();
        overlay.apply_selection(&Selection::Location(loc_a.clone()), &tab.project);
        overlay.show_resize_handles = true;
        let (_, group_locked_shapes) = frame_shapes(&ctx, viewport, &tab.project, false, &overlay);
        assert!(
            filled_rects(&group_locked_shapes, resize_bg).is_empty(),
            "group-locked member must not draw a resize handle"
        );
        let unlocked_project = demo_project();
        let mut overlay = CanvasOverlay::new();
        overlay.apply_selection(&Selection::Location(loc_a.clone()), &unlocked_project);
        overlay.show_resize_handles = true;
        let (_, unlocked_shapes) = frame_shapes(&ctx, viewport, &unlocked_project, false, &overlay);
        assert_eq!(filled_rects(&unlocked_shapes, resize_bg).len(), 1);
    }

    // ------------------------------------------------------------------
    // Критерий 5: контекстное меню hide/lock для всех типов объектов
    // ------------------------------------------------------------------

    #[test]
    fn context_menu_hide_and_lock_commands_toggle_flags_and_history() {
        let viewport = input_viewport();
        let loc_a = LocationId::from("loc-a");
        let loc_b = LocationId::from("loc-b");
        let note_1 = NoteId::from("note-1");
        let note_2 = NoteId::from("note-2");
        let way_flex = PathId::from("way-flex");
        let grp_1 = GroupId::from("grp-1");

        // Right-click a standalone location and hide it through the menu keyboard.
        let mut tab = input_tab();
        let mut state = CanvasState::new();
        let pointer = screen_at(&tab, [990.0, 320.0]);
        handle_canvas_input(
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::secondary_click(pointer, SelectModifiers::NONE),
        );
        let menu = state.context_menu.clone().expect("location menu");
        assert_eq!(menu.target, ContextTarget::Location(loc_b.clone()));
        assert_eq!(
            menu_command(&menu.model(), "Скрыть"),
            ContextCommand::SetLocationHidden(loc_b.clone(), true)
        );
        assert_eq!(
            menu_command(&menu.model(), "Заблокировать"),
            ContextCommand::SetLocationLocked(loc_b.clone(), true)
        );
        key_input(&mut tab, &mut state, Key::ArrowDown);
        assert_eq!(
            state
                .context_menu
                .as_ref()
                .and_then(|menu| menu.highlighted_command().cloned()),
            Some(ContextCommand::SetLocationHidden(loc_b.clone(), true))
        );
        let outcome = key_input(&mut tab, &mut state, Key::Enter);
        assert!(outcome.repaint);
        assert!(state.context_menu.is_none());
        assert!(
            tab.project
                .locations
                .iter()
                .find(|l| l.id == loc_b)
                .unwrap()
                .hidden
        );
        assert_eq!(
            tab.selection,
            Selection::None,
            "hiding removes the object from canvas selection"
        );
        assert_eq!(tab.history.undo_len(), 1);

        // In ghost mode the hidden location menu offers «Показать» and restores it.
        state.show_hidden = true;
        let pointer = screen_at(&tab, [990.0, 320.0]);
        handle_canvas_input(
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::secondary_click(pointer, SelectModifiers::NONE),
        );
        let menu = state.context_menu.clone().expect("hidden location menu");
        assert_eq!(menu.target, ContextTarget::Location(loc_b.clone()));
        assert_eq!(
            menu_command(&menu.model(), "Показать"),
            ContextCommand::SetLocationHidden(loc_b.clone(), false)
        );
        key_input(&mut tab, &mut state, Key::ArrowDown);
        let outcome = key_input(&mut tab, &mut state, Key::Enter);
        assert!(outcome.repaint);
        assert!(
            !tab.project
                .locations
                .iter()
                .find(|l| l.id == loc_b)
                .unwrap()
                .hidden
        );
        assert_eq!(tab.history.undo_len(), 2);
        state.show_hidden = false;

        // Lock location via the menu (ArrowDown twice to «Заблокировать»).
        let pointer = screen_at(&tab, [990.0, 320.0]);
        handle_canvas_input(
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::secondary_click(pointer, SelectModifiers::NONE),
        );
        key_input(&mut tab, &mut state, Key::ArrowDown);
        key_input(&mut tab, &mut state, Key::ArrowDown);
        assert_eq!(
            state
                .context_menu
                .as_ref()
                .and_then(|menu| menu.highlighted_command().cloned()),
            Some(ContextCommand::SetLocationLocked(loc_b.clone(), true))
        );
        let outcome = key_input(&mut tab, &mut state, Key::Enter);
        assert!(outcome.repaint);
        assert!(
            tab.project
                .locations
                .iter()
                .find(|l| l.id == loc_b)
                .unwrap()
                .locked
        );
        assert_eq!(tab.history.undo_len(), 3);
        let menu = context_menu_for(
            &tab.project,
            &ContextTarget::Location(loc_b.clone()),
            &tab.selection,
        );
        assert_eq!(
            menu_command(&menu, "Разблокировать"),
            ContextCommand::SetLocationLocked(loc_b.clone(), false)
        );
        assert!(menu_item(&menu, "Скрыть").enabled);
        assert!(menu_item(&menu, "Открыть свойства").enabled);
        for disabled in [
            "Переименовать",
            "Добавить точку привязки",
            "Наверх",
            "Удалить локацию",
        ] {
            let item = menu_item(&menu, disabled);
            assert!(
                !item.enabled,
                "locked location item {disabled} must be disabled"
            );
            assert!(!item.is_actionable());
        }
        let outcome = apply_context_command(
            &mut tab,
            &mut state,
            viewport,
            menu_command(&menu, "Разблокировать"),
        );
        assert!(outcome.repaint);
        assert!(
            !tab.project
                .locations
                .iter()
                .find(|l| l.id == loc_b)
                .unwrap()
                .locked
        );
        assert_eq!(tab.history.undo_len(), 4);

        // Path menu: hide/lock/restore and disabled editing when locked.
        let menu = context_menu_for(
            &tab.project,
            &ContextTarget::Path(way_flex.clone()),
            &Selection::None,
        );
        assert_eq!(
            menu_command(&menu, "Скрыть"),
            ContextCommand::SetPathHidden(way_flex.clone(), true)
        );
        assert_eq!(
            menu_command(&menu, "Заблокировать"),
            ContextCommand::SetPathLocked(way_flex.clone(), true)
        );
        let undo_before = tab.history.undo_len();
        let outcome = apply_context_command(
            &mut tab,
            &mut state,
            viewport,
            ContextCommand::SetPathHidden(way_flex.clone(), true),
        );
        assert!(outcome.repaint);
        assert!(project_path(&tab.project, &way_flex).hidden);
        assert_eq!(tab.history.undo_len(), undo_before + 1);
        let hidden_path_menu = context_menu_for(
            &tab.project,
            &ContextTarget::Path(way_flex.clone()),
            &Selection::None,
        );
        assert_eq!(
            menu_command(&hidden_path_menu, "Показать"),
            ContextCommand::SetPathHidden(way_flex.clone(), false)
        );
        assert!(
            apply_context_command(
                &mut tab,
                &mut state,
                viewport,
                ContextCommand::SetPathHidden(way_flex.clone(), false),
            )
            .repaint
        );
        assert!(
            apply_context_command(
                &mut tab,
                &mut state,
                viewport,
                ContextCommand::SetPathLocked(way_flex.clone(), true),
            )
            .repaint
        );
        assert!(project_path(&tab.project, &way_flex).locked);
        let locked_path_menu = context_menu_for(
            &tab.project,
            &ContextTarget::Path(way_flex.clone()),
            &Selection::None,
        );
        assert_eq!(
            menu_command(&locked_path_menu, "Разблокировать"),
            ContextCommand::SetPathLocked(way_flex.clone(), false)
        );
        for disabled in [
            "Изгибистая",
            "Гибкая",
            "В одну сторону",
            "Развернуть направление",
            "Добавить изгиб",
            "Наверх",
            "Удалить путь",
        ] {
            let item = menu_item(&locked_path_menu, disabled);
            assert!(
                !item.enabled,
                "locked path item {disabled} must be disabled"
            );
        }
        assert!(menu_item(&locked_path_menu, "Скрыть").enabled);
        let shape_before = project_path(&tab.project, &way_flex).shape;
        let outcome = apply_context_command(
            &mut tab,
            &mut state,
            viewport,
            ContextCommand::SetPathShape(way_flex.clone(), PathShape::Angular),
        );
        assert!(!outcome.repaint);
        assert_eq!(project_path(&tab.project, &way_flex).shape, shape_before);

        // Note menu: hide/lock/restore and disabled editing when locked.
        let menu = context_menu_for(
            &tab.project,
            &ContextTarget::Note(note_2.clone()),
            &Selection::None,
        );
        assert_eq!(
            menu_command(&menu, "Скрыть"),
            ContextCommand::SetNoteHidden(note_2.clone(), true)
        );
        assert_eq!(
            menu_command(&menu, "Заблокировать"),
            ContextCommand::SetNoteLocked(note_2.clone(), true)
        );
        assert!(
            apply_context_command(
                &mut tab,
                &mut state,
                viewport,
                ContextCommand::SetNoteHidden(note_2.clone(), true),
            )
            .repaint
        );
        assert!(
            tab.project
                .notes
                .iter()
                .find(|n| n.id == note_2)
                .unwrap()
                .hidden
        );
        let hidden_note_menu = context_menu_for(
            &tab.project,
            &ContextTarget::Note(note_2.clone()),
            &Selection::None,
        );
        assert_eq!(
            menu_command(&hidden_note_menu, "Показать"),
            ContextCommand::SetNoteHidden(note_2.clone(), false)
        );
        assert!(
            apply_context_command(
                &mut tab,
                &mut state,
                viewport,
                ContextCommand::SetNoteHidden(note_2.clone(), false),
            )
            .repaint
        );
        assert!(
            apply_context_command(
                &mut tab,
                &mut state,
                viewport,
                ContextCommand::SetNoteLocked(note_2.clone(), true),
            )
            .repaint
        );
        let locked_note_menu = context_menu_for(
            &tab.project,
            &ContextTarget::Note(note_2.clone()),
            &Selection::None,
        );
        assert_eq!(
            menu_command(&locked_note_menu, "Разблокировать"),
            ContextCommand::SetNoteLocked(note_2.clone(), false)
        );
        for disabled in [
            "Редактировать заголовок",
            "Пергамент",
            "Наверх",
            "Удалить заметку",
        ] {
            assert!(
                !menu_item(&locked_note_menu, disabled).enabled,
                "locked note item {disabled} must be disabled"
            );
        }
        let note_before = tab
            .project
            .notes
            .iter()
            .find(|n| n.id == note_2)
            .unwrap()
            .clone();
        assert!(
            !apply_context_command(
                &mut tab,
                &mut state,
                viewport,
                ContextCommand::SetNoteTone(note_2.clone(), NoteTone::Wine),
            )
            .repaint
        );
        assert_eq!(
            tab.project.notes.iter().find(|n| n.id == note_2).unwrap(),
            &note_before
        );

        // Group menu: hide/lock inherit to members; labels toggle to Показать/Разблокировать.
        let menu = context_menu_for(
            &tab.project,
            &ContextTarget::Group(grp_1.clone()),
            &Selection::None,
        );
        assert_eq!(
            menu_command(&menu, "Скрыть"),
            ContextCommand::SetGroupHidden(grp_1.clone(), true)
        );
        assert_eq!(
            menu_command(&menu, "Заблокировать"),
            ContextCommand::SetGroupLocked(grp_1.clone(), true)
        );
        assert!(
            apply_context_command(
                &mut tab,
                &mut state,
                viewport,
                ContextCommand::SetGroupHidden(grp_1.clone(), true),
            )
            .repaint
        );
        assert!(effective_group_hidden(&tab.project, &grp_1));
        assert!(
            tab.project
                .locations
                .iter()
                .find(|l| l.id == loc_a)
                .is_some_and(|loc| effective_location_hidden(&tab.project, loc))
        );
        assert!(
            tab.project
                .notes
                .iter()
                .find(|n| n.id == note_1)
                .is_some_and(|note| effective_note_hidden(&tab.project, note))
        );
        let hidden_group_menu = context_menu_for(
            &tab.project,
            &ContextTarget::Group(grp_1.clone()),
            &Selection::None,
        );
        assert_eq!(
            menu_command(&hidden_group_menu, "Показать"),
            ContextCommand::SetGroupHidden(grp_1.clone(), false)
        );
        assert!(
            apply_context_command(
                &mut tab,
                &mut state,
                viewport,
                ContextCommand::SetGroupHidden(grp_1.clone(), false),
            )
            .repaint
        );
        assert!(
            apply_context_command(
                &mut tab,
                &mut state,
                viewport,
                ContextCommand::SetGroupLocked(grp_1.clone(), true),
            )
            .repaint
        );
        let locked_group_menu = context_menu_for(
            &tab.project,
            &ContextTarget::Group(grp_1.clone()),
            &Selection::None,
        );
        assert_eq!(
            menu_command(&locked_group_menu, "Разблокировать"),
            ContextCommand::SetGroupLocked(grp_1.clone(), false)
        );
        for disabled in ["Переименовать", "Наверх", "Разгруппировать"]
        {
            assert!(
                !menu_item(&locked_group_menu, disabled).enabled,
                "locked group item {disabled} must be disabled"
            );
        }
        assert!(menu_item(&locked_group_menu, "Скрыть").enabled);
        // Undo still works for hide/lock mutations: the last lock is reverted as history.
        let undo_before = tab.history.undo_len();
        assert!(tab.undo());
        assert!(!effective_group_locked(&tab.project, &grp_1));
        assert_eq!(tab.history.undo_len(), undo_before - 1);
    }

    // ------------------------------------------------------------------
    // Критерий 7: measured Around с заметками и согласованность hit-test/рендера
    // ------------------------------------------------------------------

    fn around_project(ctx: &Context) -> (Project, NoteId, PathId, f32, f32) {
        let loc_a = Location {
            id: LocationId::from("loc-a"),
            title: "Запад".to_owned(),
            description: String::new(),
            image: AssetId::from("asset-a"),
            x: 0.0,
            y: 0.0,
            width: 300.0,
            aspect: 1.5,
            anchors: vec![Anchor {
                id: AnchorId::from("pin-a"),
                name: "Выход".to_owned(),
                u: 0.9,
                v: 0.5,
                size: None,
            }],
            z_index: 0,
            group_id: None,
            hidden: false,
            locked: false,
        };
        let loc_b = Location {
            id: LocationId::from("loc-b"),
            title: "Восток".to_owned(),
            description: String::new(),
            image: AssetId::from("asset-b"),
            x: 900.0,
            y: 0.0,
            width: 300.0,
            aspect: 1.5,
            anchors: vec![Anchor {
                id: AnchorId::from("pin-b"),
                name: "Вход".to_owned(),
                u: 0.1,
                v: 0.5,
                size: None,
            }],
            z_index: 0,
            group_id: None,
            hidden: false,
            locked: false,
        };
        let loc_top = Location {
            id: LocationId::from("loc-top"),
            title: "Северный барьер".to_owned(),
            description: String::new(),
            image: AssetId::from("asset-a"),
            x: 430.0,
            y: -260.0,
            width: 300.0,
            aspect: 1.2,
            anchors: Vec::new(),
            z_index: 0,
            group_id: None,
            hidden: false,
            locked: false,
        };
        let note = Note {
            id: NoteId::from("note-around"),
            x: 470.0,
            y: 40.0,
            width: NOTE_DEFAULT_WIDTH,
            height: None,
            tone: NoteTone::Parchment,
            title: "Длинная заметка на пути".to_owned(),
            text: "Ш".repeat(300),
            z_index: 3,
            group_id: None,
            attachment: None,
            hidden: false,
            locked: false,
        };
        let path = Path {
            id: PathId::from("way-around-note"),
            from: AnchorId::from("pin-a"),
            to: AnchorId::from("pin-b"),
            name: "Обход заметки".to_owned(),
            duration: "2 часа".to_owned(),
            travel_hours: 2.0,
            kind: PathKind::Road,
            shape: PathShape::Curved,
            routing: PathRouting::Around,
            bidirectional: false,
            bend: 0.0,
            waypoints: Vec::new(),
            description: String::new(),
            z_index: DEFAULT_PATH_Z,
            hidden: false,
            locked: false,
        };
        let project = Project {
            title: "Measured Around".to_owned(),
            locations: vec![loc_a, loc_b, loc_top],
            paths: vec![path],
            notes: vec![note],
            groups: Vec::new(),
        };
        let estimated = note_height(&project.notes[0]);
        let measured = layout::note_effective_height_world(ctx, &project.notes[0]);
        (
            project,
            NoteId::from("note-around"),
            PathId::from("way-around-note"),
            estimated,
            measured,
        )
    }

    #[test]
    fn measured_around_note_geometry_and_hit_test_render_consistency() {
        let ctx = headless_ctx();
        let viewport = input_viewport();
        let (project, note_id, path_id, estimated, measured) = around_project(&ctx);
        assert!(
            measured > estimated + 24.0,
            "wide glyphs must need more lines than the estimate: measured={measured}, estimated={estimated}"
        );
        {
            let note = &project.notes[0];
            assert!(note.y < 100.0);
            assert!(note.y + estimated > 100.0);
            assert!(note.y + measured > note.y + estimated);
        }
        let path = project_path(&project, &path_id).clone();
        let mut heights = HashMap::new();
        heights.insert(note_id.clone(), measured);
        let geom_measured =
            path_geometry_with_note_heights(&project, &path, Some(&heights)).expect("measured");
        let geom_estimated =
            path_geometry_with_note_heights(&project, &path, None).expect("estimated");
        let estimated_rect = note_rect(&project.notes[0]);
        let measured_rect = WorldRect::new(
            estimated_rect.x,
            estimated_rect.y,
            estimated_rect.width,
            measured,
        );
        let shrunk_measured = WorldRect::new(
            measured_rect.x + 1.0,
            measured_rect.y + 1.0,
            measured_rect.width - 2.0,
            measured_rect.height - 2.0,
        );
        let mut max_diff: f32 = 0.0;
        for step in 1..20 {
            let t = step as f32 / 20.0;
            let point_measured = geom_measured.point_at(t);
            let point_estimated = geom_estimated.point_at(t);
            max_diff = max_diff.max(
                (point_measured[0] - point_estimated[0])
                    .hypot(point_measured[1] - point_estimated[1]),
            );
            assert!(
                !shrunk_measured.contains(point_measured),
                "measured Around route crosses the measured note at t={t}: {point_measured:?}"
            );
        }
        assert!(
            max_diff > 20.0,
            "measured note height must change Around geometry, max_diff={max_diff}"
        );

        // Hidden note is not an obstacle: the route stops detouring around it.
        let mut hidden_note = project.clone();
        hidden_note.notes[0].hidden = true;
        let geom_hidden_note = path_geometry_with_note_heights(&hidden_note, &path, Some(&heights))
            .expect("hidden note geometry");
        let hidden_mid = geom_hidden_note.point_at(0.5);
        assert!(
            (hidden_mid[1] - 100.0).abs() < 8.0,
            "hidden note must not be an obstacle: midpoint={hidden_mid:?}"
        );
        let measured_mid = geom_measured.point_at(0.5);
        assert!(
            (measured_mid[1] - 100.0).abs() > 20.0,
            "visible note must force a detour: midpoint={measured_mid:?}"
        );

        // Hidden foreign location is not an obstacle: removing the top barrier lets the
        // route pass above the note instead of detouring below it.
        let mut hidden_barrier = project.clone();
        hidden_barrier.locations[2].hidden = true;
        let geom_hidden_barrier =
            path_geometry_with_note_heights(&hidden_barrier, &path, Some(&heights))
                .expect("hidden barrier geometry");
        let barrier_diff = (geom_hidden_barrier.point_at(0.5)[1] - measured_mid[1]).abs();
        assert!(
            barrier_diff > 20.0,
            "hidden foreign location must not act as an obstacle, diff={barrier_diff}"
        );
        let mut both_hidden = hidden_note.clone();
        both_hidden.locations[2].hidden = true;
        let geom_both_hidden = path_geometry_with_note_heights(&both_hidden, &path, Some(&heights))
            .expect("both hidden geometry");
        let both_hidden_mid = geom_both_hidden.point_at(0.5);
        assert!(
            (both_hidden_mid[1] - 100.0).abs() < 8.0,
            "hidden note and location must leave the straight route: midpoint={both_hidden_mid:?}"
        );

        // Hit-test uses the same measured label layout and measured note height as render.
        let labels = layout_canvas_labels(&ctx, &project);
        let label = labels
            .iter()
            .find(|label| label.path_id == path_id)
            .expect("measured Around label");
        let label_hit = hit_test_with_labels_note_heights_and_hidden(
            &project,
            label.rect.center(),
            None,
            None,
            &labels,
            Some(&heights),
            false,
        );
        assert!(
            matches!(label_hit, Some(HitTarget::PathLabel { path_id: ref hit_id }) if hit_id == &path_id),
            "hit-test must share the measured label layout with render: {label_hit:?}"
        );
        let world = [
            project.notes[0].x + 60.0,
            project.notes[0].y + estimated + 20.0,
        ];
        assert!(world[1] < project.notes[0].y + measured - 2.0);
        let measured_hit = hit_test_with_labels_note_heights_and_hidden(
            &project,
            world,
            None,
            None,
            &labels,
            Some(&heights),
            false,
        );
        assert!(
            matches!(measured_hit, Some(HitTarget::Note { note_id: ref hit_id }) if hit_id == &note_id),
            "lower measured note region must hit the note: {measured_hit:?}"
        );
        let estimated_hit = hit_test_with_labels_note_heights_and_hidden(
            &project, world, None, None, &labels, None, false,
        );
        assert!(
            !matches!(estimated_hit, Some(HitTarget::Note { note_id: ref hit_id }) if hit_id == &note_id),
            "estimate must not hit below the estimated note rect: {estimated_hit:?}"
        );

        // Measured egui input selects/opens inline in that lower region.
        let mut tab = menu_tab(project.clone());
        let mut state = CanvasState::new();
        let pointer = screen_at(&tab, world);
        let outcome = handle_canvas_input_with_measured_labels(
            &ctx,
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::click(pointer, SelectModifiers::NONE),
        );
        assert!(outcome.repaint);
        assert_eq!(tab.selection, Selection::Note(note_id.clone()));
        assert!(tab.inline_edit.is_none());
        let outcome = handle_canvas_input_with_measured_labels(
            &ctx,
            &mut tab,
            &mut state,
            viewport,
            &CanvasInput::double_click(pointer, SelectModifiers::NONE),
        );
        assert!(outcome.repaint);
        assert_eq!(
            tab.inline_edit.as_ref().map(|edit| edit.target.clone()),
            Some(InlineTarget::NoteText(note_id.clone()))
        );
        let _ = actions::cancel_inline_edit(&mut tab);
        assert!(tab.inline_edit.is_none());

        // Renderer draws the path and its measured label; frame info is consistent.
        let overlay = CanvasOverlay::new();
        let (info, shapes) = frame_shapes(&ctx, viewport, &project, false, &overlay);
        assert_eq!(info.paths_drawn, 1);
        assert_eq!(info.labels_drawn, 1);
        assert_eq!(info.notes_drawn, 1);
        assert_eq!(info.locations_drawn, 3);
        let texts: Vec<String> = text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        assert!(texts.iter().any(|text| text == "Обход заметки"));
        assert!(texts.iter().any(|text| text == "Длинная заметка на пути"));
    }

    fn frame_shapes_named(
        ctx: &Context,
        viewport: Rect,
        project: &Project,
        show_hidden: bool,
        show_anchor_names: bool,
        overlay: &CanvasOverlay,
    ) -> (CanvasFrameInfo, Vec<ClippedShape>) {
        let assets = AssetStore::default();
        let mut textures = TextureCache::default();
        let state =
            CanvasRenderState::new(project, &assets, Camera::default(), TabId::new(1), overlay)
                .with_show_hidden(show_hidden)
                .with_show_anchor_names(show_anchor_names);
        let mut info = None;
        let mut output = ctx.run_ui(input(), |ui| {
            info = Some(render_canvas(ui.painter(), viewport, &state, &mut textures));
        });
        output.textures_delta.clear();
        (info.expect("render_canvas must run"), output.shapes)
    }

    fn circle_radii(shapes: &[ClippedShape]) -> Vec<f32> {
        let mut out = Vec::new();
        for clipped in shapes {
            visit_shapes(&clipped.shape, &mut |shape| {
                if let egui::Shape::Circle(circle) = shape {
                    out.push(circle.radius);
                }
            });
        }
        out
    }

    fn line_segments_of_color(shapes: &[ClippedShape], color: Color32) -> Vec<[Pos2; 2]> {
        let mut out = Vec::new();
        for clipped in shapes {
            visit_shapes(&clipped.shape, &mut |shape| {
                if let egui::Shape::LineSegment { points, stroke } = shape
                    && stroke.color == color
                {
                    out.push(*points);
                }
            });
        }
        out
    }

    // ------------------------------------------------------------------
    // Критерии 3 и 5: размер якорей, имена точек, ручка размера
    // ------------------------------------------------------------------

    #[test]
    fn anchor_names_render_with_plaques_clip_flip_and_never_capture_hit_test() {
        let ctx = headless_ctx();
        let viewport = input_viewport();
        let project = demo_project();
        let overlay = CanvasOverlay::new();
        let panel_2 = palette::palette().panel_2;
        let (info, shapes) = frame_shapes_named(&ctx, viewport, &project, false, true, &overlay);
        assert_eq!(info.anchors_drawn, 4);
        assert_eq!(info.anchor_names_drawn, 4);
        let texts = text_positions(&shapes);
        for name in [
            "Северные ворота",
            "Смотровая площадка",
            "Рыночная площадь",
            "Южные ворота",
        ] {
            let (_, pos, size) = texts
                .iter()
                .find(|(text, _, _)| text == name)
                .unwrap_or_else(|| panic!("anchor name {name:?} must be painted"));
            assert!(size.x > 0.0 && size.y > 0.0);
            let plaque = filled_rects(&shapes, panel_2)
                .into_iter()
                .find(|rect| rect.contains(*pos));
            assert!(plaque.is_some(), "name {name:?} must sit on a dark plaque");
        }
        // Name plaque of pin-a is drawn to the right of its marker.
        let anchor = anchor_of(
            &project,
            &LocationId::from("loc-a"),
            &AnchorId::from("pin-a"),
        );
        let radius = layout::anchor_marker_radius(anchor);
        let (_, pos, _) = texts
            .iter()
            .find(|(text, _, _)| text == "Северные ворота")
            .expect("pin-a name");
        assert!(pos.x > 60.0 + radius, "name must be right of the marker");

        // The name plaque does not intercept anchor hit-testing or selection clicks.
        let plaque_point = [60.0 + radius + 18.0, 40.0];
        assert!(
            hit_test_anchor_with_hidden(&project, plaque_point, false).is_none(),
            "anchor name plaque must not extend anchor hit radius"
        );
        let hit = hit_test_with_labels_note_heights_and_hidden(
            &project,
            plaque_point,
            None,
            None,
            &[],
            None,
            false,
        );
        assert!(
            !matches!(hit, Some(HitTarget::Anchor { ref anchor_id, .. }) if anchor_id == &AnchorId::from("pin-a")),
            "anchor name plaque must not be hit-tested as the anchor: {hit:?}"
        );
        let mut tab = menu_tab(project.clone());
        let mut state = CanvasState::new();
        click_world(&mut tab, &mut state, plaque_point, SelectModifiers::NONE);
        release_world(&mut tab, &mut state, plaque_point, SelectModifiers::NONE);
        assert_ne!(
            tab.selection,
            Selection::Anchor(AnchorId::from("pin-a")),
            "clicking the name plaque must not select the anchor"
        );

        // Long names are clamped to ANCHOR_NAME_MAX_WIDTH (180 px) and stay on screen.
        let mut long_project = demo_project();
        long_project.locations[0].anchors[0].name =
            "Очень длинное имя точки привязки которое обязательно обрежется на плашке".to_owned();
        let (info, shapes) =
            frame_shapes_named(&ctx, viewport, &long_project, false, true, &overlay);
        assert_eq!(info.anchor_names_drawn, 4);
        let long_texts: Vec<_> = text_positions(&shapes)
            .into_iter()
            .filter(|(text, _, _)| text.starts_with("Очень длинное имя"))
            .collect();
        assert_eq!(long_texts.len(), 1, "long anchor name must be painted once");
        assert!(
            long_texts[0].2.x <= 180.0 + 0.01,
            "long anchor name must be clamped to 180 px, got {}",
            long_texts[0].2.x
        );
        assert!(long_texts[0].1.x + long_texts[0].2.x <= viewport.right());

        // Near the right viewport edge the plaque flips to the left side.
        let mut edge_project = demo_project();
        edge_project.locations[1].x = 1180.0;
        let (info, shapes) =
            frame_shapes_named(&ctx, viewport, &edge_project, false, true, &overlay);
        assert_eq!(info.anchor_names_drawn, 4);
        let (_, pos, size) = text_positions(&shapes)
            .into_iter()
            .find(|(text, _, _)| text == "Рыночная площадь")
            .expect("pin-c name at the right edge");
        assert!(
            pos.x + size.x <= viewport.right() - 2.0 + 0.01,
            "flipped plaque must stay inside the viewport"
        );
        assert!(
            pos.x
                < 1180.0 + 150.0
                    - layout::anchor_marker_radius(anchor_of(
                        &edge_project,
                        &LocationId::from("loc-b"),
                        &AnchorId::from("pin-c")
                    )),
            "right-edge plaque must be drawn to the left of the marker"
        );

        // show_anchor_names=false hides names but keeps markers and hit-testing.
        let (info, shapes) = frame_shapes_named(&ctx, viewport, &project, false, false, &overlay);
        assert_eq!(info.anchors_drawn, 4);
        assert_eq!(info.anchor_names_drawn, 0);
        let texts: Vec<String> = text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        for name in [
            "Северные ворота",
            "Смотровая площадка",
            "Рыночная площадь",
            "Южные ворота",
        ] {
            assert!(
                !texts.iter().any(|text| text == name),
                "{name:?} must be hidden"
            );
        }
        assert_eq!(
            hit_test_anchor_with_hidden(&project, [60.0, 40.0], false),
            Some((AnchorId::from("pin-a"), LocationId::from("loc-a")))
        );

        // Hidden anchors show names only in ghost mode (semi-transparent).
        let project = hidden_project();
        let (info, shapes) = frame_shapes_named(&ctx, viewport, &project, false, true, &overlay);
        assert_eq!(info.anchors_drawn, 4);
        assert_eq!(info.anchor_names_drawn, 4);
        assert!(
            !text_positions(&shapes)
                .iter()
                .any(|(text, _, _)| text == "Вход")
        );
        let (info, shapes) = frame_shapes_named(&ctx, viewport, &project, true, true, &overlay);
        assert_eq!(info.anchors_drawn, 5);
        assert_eq!(info.anchor_names_drawn, 5);
        assert!(
            text_positions(&shapes)
                .iter()
                .any(|(text, _, _)| text == "Вход"),
            "hidden anchor name must appear in ghost mode"
        );
        let opacity = text_opacity(&shapes, "Вход").expect("ghost anchor name");
        assert_close(opacity, 0.4, 1e-3);
        let (info, shapes) = frame_shapes_named(&ctx, viewport, &project, true, false, &overlay);
        assert_eq!(info.anchor_names_drawn, 0);
        assert!(
            !text_positions(&shapes)
                .iter()
                .any(|(text, _, _)| text == "Вход")
        );
        // CanvasRenderState defaults and builder.
        let assets = AssetStore::default();
        let state = CanvasRenderState::new(
            &project,
            &assets,
            Camera::default(),
            TabId::new(1),
            &overlay,
        );
        assert!(state.show_anchor_names);
        assert!(!state.with_show_anchor_names(false).show_anchor_names);
    }

    #[test]
    fn anchor_size_drives_marker_radius_hit_test_and_ghost_stays_standard() {
        let ctx = headless_ctx();
        let viewport = input_viewport();
        let overlay = CanvasOverlay::new();
        let loc_a = LocationId::from("loc-a");
        let pin_a = AnchorId::from("pin-a");
        let default_radius =
            layout::anchor_marker_radius(anchor_of(&demo_project(), &loc_a, &pin_a));
        assert_close(default_radius, crate::theme::ANCHOR_RADIUS, 1e-5);

        // Marker circles use Anchor.size; default anchors keep the theme radius.
        let mut sized = demo_project();
        sized.locations[0].anchors[0].size = Some(20.0);
        let (info, shapes) = frame_shapes_named(&ctx, viewport, &sized, false, true, &overlay);
        assert_eq!(info.anchors_drawn, 4);
        let radii = circle_radii(&shapes);
        assert!(
            radii.iter().any(|radius| (radius - 20.0).abs() <= 1e-3),
            "sized anchor must draw a 20 px radius circle: {radii:?}"
        );
        assert!(
            radii
                .iter()
                .any(|radius| (radius - default_radius).abs() <= 1e-3),
            "default anchors must keep the standard radius"
        );
        // Selected marker scales its ring/dot with the custom size.
        let mut overlay = CanvasOverlay::new();
        overlay.apply_selection(&Selection::Anchor(pin_a.clone()), &sized);
        let (_, selected_shapes) =
            frame_shapes_named(&ctx, viewport, &sized, false, false, &overlay);
        let selected_radii = circle_radii(&selected_shapes);
        assert!(selected_radii.iter().any(|r| (r - 20.0).abs() <= 1e-3));

        // Geometry hit-test uses ANCHOR_HIT_RADIUS.max(size + 4.0).
        use crate::geometry::hit_test::anchor_hit_radius;
        let base = demo_project();
        assert_close(
            anchor_hit_radius(anchor_of(&base, &loc_a, &pin_a)),
            14.0,
            1e-5,
        );
        let point_20 = [60.0 + 20.0, 40.0];
        assert!(hit_test_anchor_with_hidden(&base, point_20, false).is_none());
        let mut project = demo_project();
        project.locations[0].anchors[0].size = Some(20.0);
        assert_close(
            anchor_hit_radius(anchor_of(&project, &loc_a, &pin_a)),
            24.0,
            1e-5,
        );
        assert_eq!(
            hit_test_anchor_with_hidden(&project, point_20, false),
            Some((pin_a.clone(), loc_a.clone()))
        );
        let hit = hit_test_with_labels_note_heights_and_hidden(
            &project,
            point_20,
            None,
            None,
            &[],
            None,
            false,
        );
        assert!(
            matches!(hit, Some(HitTarget::Anchor { ref anchor_id, .. }) if anchor_id == &pin_a),
            "full hit-test must use the enlarged anchor radius: {hit:?}"
        );
        let point_25 = [60.0 + 25.0, 40.0];
        assert!(hit_test_anchor_with_hidden(&project, point_25, false).is_none());
        project.locations[0].anchors[0].size = Some(28.0);
        assert_eq!(
            hit_test_anchor_with_hidden(&project, point_25, false),
            Some((pin_a.clone(), loc_a.clone()))
        );
        // Small custom sizes never shrink below the standard hit radius.
        project.locations[0].anchors[0].size = Some(4.0);
        assert_close(
            anchor_hit_radius(anchor_of(&project, &loc_a, &pin_a)),
            14.0,
            1e-5,
        );
        assert!(hit_test_anchor_with_hidden(&project, point_20, false).is_none());

        // Ghost preview always uses the standard ANCHOR_RADIUS, never Anchor.size.
        let ghost = AnchorGhost {
            location_id: loc_a.clone(),
            u: 0.5,
            v: 0.5,
            world: [150.0, 100.0],
        };
        let mut ghost_shapes = Vec::new();
        let output = ctx.run_ui(input(), |ui| {
            paint_anchor_ghost(ui.painter(), viewport, Camera::default(), &ghost);
        });
        ghost_shapes.extend(output.shapes.iter().cloned());
        let mut output = output;
        output.textures_delta.clear();
        drop(output);
        let ghost_radii = circle_radii(&ghost_shapes);
        assert!(
            ghost_radii
                .iter()
                .any(|radius| (radius - default_radius).abs() <= 1e-3),
            "ghost marker must keep the standard radius: {ghost_radii:?}"
        );
        assert!(
            ghost_radii
                .iter()
                .all(|radius| (radius - 20.0).abs() > 1e-3),
            "ghost must not use a custom Anchor.size"
        );
    }

    #[test]
    fn anchor_resize_handle_in_v_drags_size_with_clamp_undo_esc_and_guards() {
        let ctx = headless_ctx();
        let viewport = input_viewport();
        let loc_a = LocationId::from("loc-a");
        let pin_a = AnchorId::from("pin-a");
        let default_radius =
            layout::anchor_marker_radius(anchor_of(&demo_project(), &loc_a, &pin_a));
        let resize_bg = palette::palette().resize_bg;

        let mut tab = input_tab();
        let mut state = CanvasState::new();
        let center = anchor_world_pos_by_id(&tab.project, &pin_a).expect("pin-a");
        let handle =
            layout::anchor_resize_handle_world_pos(center, default_radius, tab.camera.zoom);
        // Not selected: no resize handle target in hover.
        hover_world(&mut tab, &mut state, handle);
        assert_eq!(state.hover.anchor_resize_handle, None);
        // Selecting the anchor with a plain click starts no drag.
        let outcome = click_world(&mut tab, &mut state, center, SelectModifiers::NONE);
        assert!(outcome.repaint);
        assert_eq!(tab.selection, Selection::Anchor(pin_a.clone()));
        assert!(tab.drag.is_none());
        assert_eq!(tab.history.undo_len(), 0);

        // Hover over the handle in V targets it and propagates into the overlay.
        hover_world(&mut tab, &mut state, handle);
        assert_eq!(state.hover.anchor_resize_handle, Some(pin_a.clone()));
        let mut overlay = CanvasOverlay::new();
        state.apply_to_overlay(&mut overlay);
        assert_eq!(overlay.hover_anchor_resize_handle, Some(pin_a.clone()));
        overlay.apply_selection(&tab.selection, &tab.project);
        assert_eq!(overlay.selected_anchor, Some(pin_a.clone()));
        assert!(
            !overlay.show_anchor_resize_handle,
            "apply_selection alone must not enable the tool-dependent handle"
        );
        overlay.show_anchor_resize_handle = true;
        let (_, shapes) = frame_shapes_named(&ctx, viewport, &tab.project, false, false, &overlay);
        let hover_fill = palette::palette().resize_bg_hover;
        let handles = filled_rects(&shapes, hover_fill);
        assert_eq!(
            handles.len(),
            1,
            "selected anchor in V must draw one handle"
        );
        assert_close(handles[0].center().x, handle[0], 1e-3);
        assert_close(handles[0].center().y, handle[1], 1e-3);
        overlay.hover_anchor_resize_handle = None;
        let (_, shapes) = frame_shapes_named(&ctx, viewport, &tab.project, false, false, &overlay);
        let handles = filled_rects(&shapes, resize_bg);
        assert_eq!(handles.len(), 1, "unhovered handle uses the normal fill");
        assert_close(handles[0].center().x, handle[0], 1e-3);
        assert_close(handles[0].center().y, handle[1], 1e-3);
        // With no selection, even the overlay flag cannot draw a handle.
        let mut no_selection = CanvasOverlay::new();
        no_selection.show_anchor_resize_handle = true;
        let (_, shapes) =
            frame_shapes_named(&ctx, viewport, &tab.project, false, false, &no_selection);
        assert!(filled_rects(&shapes, resize_bg).is_empty());

        // Pressing the handle starts a ResizeAnchor drag transaction, not an anchor move.
        let outcome = press_world(&mut tab, &mut state, handle, SelectModifiers::NONE);
        assert!(outcome.repaint);
        assert_eq!(tab.selection, Selection::Anchor(pin_a.clone()));
        let session = tab.drag.clone().expect("resize anchor session");
        assert!(matches!(
            &session.kind,
            DragKind::ResizeAnchor { anchor_id, location_id }
                if anchor_id == &pin_a && location_id == &loc_a
        ));
        assert_close(session.start_size, default_radius, 1e-5);
        assert_eq!((session.dx, session.dy), (0.0, 0.0));
        assert!(!session.moved);
        assert!(matches!(
            state.capture,
            Some(PointerCapture::Drag { started: false, .. })
        ));
        assert!(tab.history.in_transaction());

        // Drag along the handle diagonal: radius = start + (dx + dy) / sqrt(2).
        let delta = 7.0;
        let outcome = drag_world(
            &mut tab,
            &mut state,
            [handle[0] + delta, handle[1] + delta],
            SelectModifiers::NONE,
        );
        assert!(outcome.repaint);
        let expected = (default_radius + (delta + delta) / 2.0_f32.sqrt())
            .clamp(MIN_ANCHOR_SIZE, MAX_ANCHOR_SIZE);
        let size = anchor_of(&tab.project, &loc_a, &pin_a)
            .size
            .expect("size must be written as Some during drag");
        assert_close(size, expected, 1e-4);
        assert_eq!(tab.history.undo_len(), 0);
        assert!(tab.history.in_transaction());
        // Clamp to MAX_ANCHOR_SIZE and MIN_ANCHOR_SIZE.
        drag_world(
            &mut tab,
            &mut state,
            [handle[0] + 500.0, handle[1] + 500.0],
            SelectModifiers::NONE,
        );
        assert_eq!(
            anchor_of(&tab.project, &loc_a, &pin_a).size,
            Some(MAX_ANCHOR_SIZE)
        );
        drag_world(
            &mut tab,
            &mut state,
            [handle[0] - 500.0, handle[1] - 500.0],
            SelectModifiers::NONE,
        );
        assert_eq!(
            anchor_of(&tab.project, &loc_a, &pin_a).size,
            Some(MIN_ANCHOR_SIZE)
        );
        // Final mid-range position before release.
        let final_point = [handle[0] + 2.0, handle[1] + 2.0];
        drag_world(&mut tab, &mut state, final_point, SelectModifiers::NONE);
        let final_radius =
            (default_radius + 4.0 / 2.0_f32.sqrt()).clamp(MIN_ANCHOR_SIZE, MAX_ANCHOR_SIZE);
        assert_close(
            anchor_of(&tab.project, &loc_a, &pin_a).size.expect("size"),
            final_radius,
            1e-4,
        );
        let outcome = release_world(&mut tab, &mut state, final_point, SelectModifiers::NONE);
        assert!(outcome.repaint);
        assert!(tab.drag.is_none());
        assert!(state.capture.is_none());
        assert!(!tab.history.in_transaction());
        assert_eq!(tab.history.undo_len(), 1, "one transaction per drag");

        // Undo/Redo restore the anchor marker size.
        assert!(tab.undo());
        assert_eq!(anchor_of(&tab.project, &loc_a, &pin_a).size, None);
        assert_eq!(tab.history.undo_len(), 0);
        assert!(tab.redo());
        assert_close(
            anchor_of(&tab.project, &loc_a, &pin_a).size.expect("size"),
            final_radius,
            1e-4,
        );

        // Click on the handle without movement commits no history and keeps the size.
        let handle2 = layout::anchor_resize_handle_world_pos(center, final_radius, tab.camera.zoom);
        let outcome = click_world(&mut tab, &mut state, handle2, SelectModifiers::NONE);
        assert!(outcome.repaint);
        assert!(tab.drag.is_none());
        assert_eq!(tab.history.undo_len(), 1);
        assert_close(
            anchor_of(&tab.project, &loc_a, &pin_a).size.expect("size"),
            final_radius,
            1e-4,
        );

        // Esc cancels an active resize drag and restores the pointer-down snapshot.
        let before_cancel = tab.project.clone();
        let undo_before = tab.history.undo_len();
        press_world(&mut tab, &mut state, handle2, SelectModifiers::NONE);
        drag_world(
            &mut tab,
            &mut state,
            [handle2[0] + 20.0, handle2[1] + 20.0],
            SelectModifiers::NONE,
        );
        assert_ne!(
            anchor_of(&tab.project, &loc_a, &pin_a).size,
            Some(final_radius)
        );
        let outcome = key_input(&mut tab, &mut state, Key::Escape);
        assert!(outcome.repaint);
        assert!(state.capture.is_none());
        assert!(tab.drag.is_none());
        assert!(!tab.history.in_transaction());
        assert_eq!(tab.project, before_cancel);
        assert_eq!(tab.history.undo_len(), undo_before);
        assert_close(
            anchor_of(&tab.project, &loc_a, &pin_a).size.expect("size"),
            final_radius,
            1e-4,
        );

        // Direct action: clamp, reset to standard, no-op and locked/hidden guards.
        let mut direct = input_tab();
        assert!(actions::set_anchor_size(&mut direct, &pin_a, Some(100.0)));
        assert_eq!(
            anchor_of(&direct.project, &loc_a, &pin_a).size,
            Some(MAX_ANCHOR_SIZE)
        );
        assert!(!actions::set_anchor_size(&mut direct, &pin_a, Some(100.0)));
        assert!(actions::set_anchor_size(&mut direct, &pin_a, Some(1.0)));
        assert_eq!(
            anchor_of(&direct.project, &loc_a, &pin_a).size,
            Some(MIN_ANCHOR_SIZE)
        );
        assert!(!actions::set_anchor_size(
            &mut direct,
            &pin_a,
            Some(f32::NAN)
        ));
        assert!(actions::set_anchor_size(&mut direct, &pin_a, None));
        assert_eq!(anchor_of(&direct.project, &loc_a, &pin_a).size, None);
        assert_eq!(direct.history.undo_len(), 3);
        direct.project.locations[0].locked = true;
        assert!(!actions::set_anchor_size(&mut direct, &pin_a, Some(12.0)));
        assert!(!actions::begin_drag(
            &mut direct,
            DragKind::ResizeAnchor {
                anchor_id: pin_a.clone(),
                location_id: loc_a.clone(),
            }
        ));

        // Locked location: no handle in hover/render and no resize drag.
        let check_locked = |locked: bool, group_locked: bool| {
            let mut tab = input_tab();
            tab.selection = Selection::Anchor(pin_a.clone());
            if locked {
                tab.project.locations[0].locked = true;
            }
            if group_locked {
                tab.project.groups[0].locked = true;
            }
            let mut state = CanvasState::new();
            hover_world(&mut tab, &mut state, handle);
            assert_eq!(state.hover.anchor_resize_handle, None);
            press_world(&mut tab, &mut state, handle, SelectModifiers::NONE);
            assert!(tab.drag.is_none());
            assert!(state.capture.is_none());
            drag_world(
                &mut tab,
                &mut state,
                [handle[0] + 30.0, handle[1] + 30.0],
                SelectModifiers::NONE,
            );
            assert_eq!(anchor_of(&tab.project, &loc_a, &pin_a).size, None);
            release_world(
                &mut tab,
                &mut state,
                [handle[0] + 30.0, handle[1] + 30.0],
                SelectModifiers::NONE,
            );
            assert_eq!(tab.history.undo_len(), 0);
            let mut overlay = CanvasOverlay::new();
            overlay.apply_selection(&Selection::Anchor(pin_a.clone()), &tab.project);
            overlay.show_anchor_resize_handle = true;
            let (_, shapes) =
                frame_shapes_named(&ctx, viewport, &tab.project, false, false, &overlay);
            assert!(
                filled_rects(&shapes, resize_bg).is_empty(),
                "locked location or group must not render an anchor resize handle"
            );
        };
        check_locked(true, false);
        check_locked(false, true);

        // Hidden location: no handle in normal or ghost mode; no resize drag.
        let pin_b = AnchorId::from("pin-b");
        let pin_b_center = anchor_world_pos_by_id(&demo_project(), &pin_b).expect("pin-b");
        let pin_b_handle =
            layout::anchor_resize_handle_world_pos(pin_b_center, default_radius, 1.0);
        let mut hidden_tab = input_tab();
        hidden_tab.selection = Selection::Anchor(pin_b.clone());
        hidden_tab.project.locations[0].hidden = true;
        let mut state = CanvasState::new();
        for show_hidden in [false, true] {
            state.show_hidden = show_hidden;
            hover_world(&mut hidden_tab, &mut state, pin_b_handle);
            assert_eq!(
                state.hover.anchor_resize_handle, None,
                "show_hidden={show_hidden}"
            );
            press_world(
                &mut hidden_tab,
                &mut state,
                pin_b_handle,
                SelectModifiers::NONE,
            );
            assert!(
                !matches!(
                    hidden_tab.drag.as_ref().map(|session| &session.kind),
                    Some(DragKind::ResizeAnchor { .. })
                ),
                "hidden anchor must not start a resize drag (show_hidden={show_hidden})"
            );
            assert!(
                anchor_of(&hidden_tab.project, &loc_a, &pin_b)
                    .size
                    .is_none(),
                "hidden anchor size must stay untouched (show_hidden={show_hidden})"
            );
            release_world(
                &mut hidden_tab,
                &mut state,
                pin_b_handle,
                SelectModifiers::NONE,
            );
            let mut overlay = CanvasOverlay::new();
            overlay.apply_selection(&Selection::Anchor(pin_b.clone()), &hidden_tab.project);
            overlay.show_anchor_resize_handle = true;
            let (_, shapes) = frame_shapes_named(
                &ctx,
                viewport,
                &hidden_tab.project,
                show_hidden,
                false,
                &overlay,
            );
            assert!(
                filled_rects(&shapes, resize_bg).is_empty(),
                "hidden anchor must not render a resize handle (show_hidden={show_hidden})"
            );
        }
        assert!(!actions::set_anchor_size(
            &mut hidden_tab,
            &pin_b,
            Some(12.0)
        ));

        // Point tool: no resize handle; pressing the handle does not resize or move.
        let mut point_tab = input_tab();
        point_tab.project.locations[0].anchors[0].size = Some(MAX_ANCHOR_SIZE);
        point_tab.selection = Selection::Anchor(pin_a.clone());
        let mut state = CanvasState::new();
        key_input(&mut point_tab, &mut state, Key::P);
        assert_eq!(point_tab.tool, Tool::Point);
        let big_handle =
            layout::anchor_resize_handle_world_pos(center, MAX_ANCHOR_SIZE, point_tab.camera.zoom);
        hover_world(&mut point_tab, &mut state, big_handle);
        assert_eq!(state.hover.anchor_resize_handle, None);
        press_world(
            &mut point_tab,
            &mut state,
            big_handle,
            SelectModifiers::NONE,
        );
        assert!(point_tab.drag.is_none());
        assert!(state.capture.is_none());
        drag_world(
            &mut point_tab,
            &mut state,
            [big_handle[0] + 20.0, big_handle[1] + 20.0],
            SelectModifiers::NONE,
        );
        release_world(
            &mut point_tab,
            &mut state,
            [big_handle[0] + 20.0, big_handle[1] + 20.0],
            SelectModifiers::NONE,
        );
        assert_eq!(
            anchor_of(&point_tab.project, &loc_a, &pin_a).size,
            Some(MAX_ANCHOR_SIZE)
        );
        let mut overlay = CanvasOverlay::new();
        overlay.apply_selection(&Selection::Anchor(pin_a.clone()), &point_tab.project);
        assert!(!overlay.show_anchor_resize_handle);
    }

    fn lines_ending_near(shapes: &[ClippedShape], target: Pos2, eps: f32) -> Vec<[Pos2; 2]> {
        let mut out = Vec::new();
        for clipped in shapes {
            visit_shapes(&clipped.shape, &mut |shape| {
                if let egui::Shape::LineSegment { points, .. } = shape
                    && ((points[0] - target).length() <= eps
                        || (points[1] - target).length() <= eps)
                {
                    out.push(*points);
                }
            });
        }
        out
    }

    fn with_note_attachment(
        mut project: Project,
        note_id: &NoteId,
        attachment: Option<NoteAttachment>,
    ) -> Project {
        project
            .notes
            .iter_mut()
            .find(|note| &note.id == note_id)
            .expect("note must exist")
            .attachment = attachment;
        project
    }

    // ------------------------------------------------------------------
    // Критерий 4: подвал заметки, линия-указатель и цели заметок
    // ------------------------------------------------------------------

    #[test]
    fn note_footer_and_leader_lines_cover_all_targets_hidden_states_and_render_consistency() {
        let ctx = headless_ctx();
        let viewport = input_viewport();
        let overlay = CanvasOverlay::new();
        let note_2 = NoteId::from("note-2");
        let loc_b = LocationId::from("loc-b");
        let pin_a = AnchorId::from("pin-a");
        let pin_b = AnchorId::from("pin-b");
        let way_curved = PathId::from("way-curved");
        let way_flex = PathId::from("way-flex");
        let grp_1 = GroupId::from("grp-1");
        let base = demo_project();

        // Direct footer labels from the shared layout helper.
        let note = base.notes.iter().find(|note| note.id == note_2).unwrap();
        assert_eq!(layout::note_target_footer(&base, note), None);
        for (attachment, expected) in [
            (
                NoteAttachment::Location {
                    location_id: loc_b.clone(),
                    u: 0.1,
                    v: 0.1,
                },
                "Северная гавань",
            ),
            (
                NoteAttachment::Anchor {
                    anchor_id: pin_b.clone(),
                    offset_x: 40.0,
                    offset_y: 30.0,
                },
                "Старый перевал · Смотровая площадка",
            ),
            (
                NoteAttachment::Path {
                    path_id: way_flex.clone(),
                },
                "Путь · Гибкая тропа",
            ),
            (
                NoteAttachment::Group {
                    group_id: grp_1.clone(),
                },
                "Группа · Северный путь",
            ),
        ] {
            let project = with_note_attachment(base.clone(), &note_2, Some(attachment.clone()));
            let note = project.notes.iter().find(|note| note.id == note_2).unwrap();
            assert_eq!(
                layout::note_target_footer(&project, note),
                Some(expected.to_owned()),
                "footer for {attachment:?}"
            );
        }

        // Without attachment the footer keeps the old hint and no leader is drawn.
        let (_, shapes) = frame_shapes_named(&ctx, viewport, &base, false, true, &overlay);
        let texts: Vec<String> = text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        assert!(texts.iter().any(|text| text == "правится здесь"));
        let base_line = palette::palette().accent.gamma_multiply(0.65);
        assert!(line_segments_of_color(&shapes, base_line).is_empty());

        // Location: footer label is drawn, leader line is intentionally absent.
        let location_project = with_note_attachment(
            base.clone(),
            &note_2,
            Some(NoteAttachment::Location {
                location_id: loc_b.clone(),
                u: 0.1,
                v: 0.1,
            }),
        );
        let (_, shapes) =
            frame_shapes_named(&ctx, viewport, &location_project, false, true, &overlay);
        let texts: Vec<String> = text_positions(&shapes)
            .into_iter()
            .map(|(text, _, _)| text)
            .collect();
        assert!(texts.iter().any(|text| text == "Северная гавань"));
        assert!(
            line_segments_of_color(&shapes, base_line).is_empty(),
            "Location attachment must not draw a leader line"
        );

        // Anchor/Path/Group: footer label + one leader line ending at the target.
        let cases = [
            (
                NoteAttachment::Anchor {
                    anchor_id: pin_b.clone(),
                    offset_x: 40.0,
                    offset_y: 30.0,
                },
                "Старый перевал · Смотровая площадка",
                anchor_world_pos_by_id(&base, &pin_b).expect("pin-b world"),
            ),
            (
                NoteAttachment::Path {
                    path_id: way_flex.clone(),
                },
                "Путь · Гибкая тропа",
                path_geometry(&base, project_path(&base, &way_flex))
                    .expect("path geometry")
                    .midpoint(),
            ),
            (
                NoteAttachment::Group {
                    group_id: grp_1.clone(),
                },
                "Группа · Северный путь",
                {
                    let probe = with_note_attachment(
                        base.clone(),
                        &note_2,
                        Some(NoteAttachment::Group {
                            group_id: grp_1.clone(),
                        }),
                    );
                    let attached = probe.notes.iter().find(|n| n.id == note_2).unwrap();
                    crate::geometry::note_link_target_point(&probe, attached)
                        .expect("group target point")
                },
            ),
        ];
        for (attachment, expected_footer, target_world) in cases {
            let project = with_note_attachment(base.clone(), &note_2, Some(attachment.clone()));
            let (info, shapes) =
                frame_shapes_named(&ctx, viewport, &project, false, true, &overlay);
            assert_eq!(info.notes_drawn, 2);
            let texts: Vec<String> = text_positions(&shapes)
                .into_iter()
                .map(|(text, _, _)| text)
                .collect();
            assert!(
                texts.iter().any(|text| text == expected_footer),
                "footer {expected_footer:?} must be painted for {attachment:?}"
            );
            let leaders = line_segments_of_color(&shapes, base_line);
            assert_eq!(leaders.len(), 1, "one leader for {attachment:?}");
            let target = pos2(target_world[0], target_world[1]);
            assert!(
                (leaders[0][0] - target).length() <= 1e-2
                    || (leaders[0][1] - target).length() <= 1e-2,
                "leader must end at the target {target:?}, got {:?}",
                leaders[0]
            );
            // Other endpoint lies on the note card boundary.
            let note = project.notes.iter().find(|n| n.id == note_2).unwrap();
            let height = layout::note_effective_height_world(&ctx, note);
            let rect = WorldRect::new(note.x, note.y, crate::geometry::note_width(note), height);
            let start_world = if (leaders[0][0] - target).length() <= 1e-2 {
                leaders[0][1]
            } else {
                leaders[0][0]
            };
            let start = [start_world.x, start_world.y];
            let on_boundary = (start[0] - rect.x).abs() < 0.05
                || (start[0] - rect.right()).abs() < 0.05
                || (start[1] - rect.y).abs() < 0.05
                || (start[1] - rect.bottom()).abs() < 0.05;
            assert!(
                on_boundary,
                "leader start {start:?} must be on the note edge {rect:?}"
            );
        }

        // Hidden target: leader is skipped in normal mode and drawn in ghost mode.
        let mut hidden_target = with_note_attachment(
            base.clone(),
            &note_2,
            Some(NoteAttachment::Anchor {
                anchor_id: pin_a.clone(),
                offset_x: 40.0,
                offset_y: 30.0,
            }),
        );
        hidden_target.locations[0].hidden = true;
        let target = pos2(60.0, 40.0);
        let (_, shapes) = frame_shapes_named(&ctx, viewport, &hidden_target, false, true, &overlay);
        assert!(
            lines_ending_near(&shapes, target, 0.1).is_empty(),
            "leader to a hidden target must be skipped normally"
        );
        let (_, shapes) = frame_shapes_named(&ctx, viewport, &hidden_target, true, true, &overlay);
        assert!(
            !lines_ending_near(&shapes, target, 0.1).is_empty(),
            "ghost mode must draw the leader to a hidden target"
        );
        assert!(
            line_segments_of_color(&shapes, base_line).is_empty(),
            "ghost leader must be rendered semi-transparently",
        );

        // Hidden note: normal mode hides both footer and leader; ghost restores them.
        let mut hidden_note = with_note_attachment(
            base.clone(),
            &note_2,
            Some(NoteAttachment::Path {
                path_id: way_curved.clone(),
            }),
        );
        hidden_note
            .notes
            .iter_mut()
            .find(|n| n.id == note_2)
            .unwrap()
            .hidden = true;
        let target = path_geometry(&hidden_note, project_path(&hidden_note, &way_curved))
            .expect("curved geometry")
            .midpoint();
        let target_pos = pos2(target[0], target[1]);
        let (_, shapes) = frame_shapes_named(&ctx, viewport, &hidden_note, false, true, &overlay);
        assert!(
            !text_positions(&shapes)
                .iter()
                .any(|(text, _, _)| text == "Путь · Соляной тракт")
        );
        assert!(lines_ending_near(&shapes, target_pos, 0.1).is_empty());
        let (_, shapes) = frame_shapes_named(&ctx, viewport, &hidden_note, true, true, &overlay);
        assert!(
            text_positions(&shapes)
                .iter()
                .any(|(text, _, _)| text == "Путь · Соляной тракт"),
            "ghost mode must paint footer of the hidden note"
        );
        assert!(
            !lines_ending_near(&shapes, target_pos, 0.1).is_empty(),
            "ghost mode must draw the leader of the hidden note"
        );
    }

    #[test]
    fn note_context_menu_attachment_choices_locked_disabled_and_apply_commands() {
        let viewport = input_viewport();
        let note_1 = NoteId::from("note-1");
        let note_2 = NoteId::from("note-2");
        let loc_a = LocationId::from("loc-a");
        let loc_b = LocationId::from("loc-b");
        let pin_a = AnchorId::from("pin-a");
        let pin_b = AnchorId::from("pin-b");
        let way_flex = PathId::from("way-flex");
        let grp_1 = GroupId::from("grp-1");
        let project = demo_project();

        // Free note: all target choices are present, enabled and inactive; no detach.
        let model = context_menu_for(
            &project,
            &ContextTarget::Note(note_2.clone()),
            &Selection::Note(note_2.clone()),
        );
        assert!(
            menu_item(&model, "Старый перевал · Северные ворота").command
                == Some(ContextCommand::AttachNoteToAnchor {
                    note_id: note_2.clone(),
                    anchor_id: pin_a.clone(),
                })
        );
        assert_eq!(
            menu_command(&model, "Старый перевал · Северные ворота"),
            ContextCommand::AttachNoteToAnchor {
                note_id: note_2.clone(),
                anchor_id: pin_a.clone(),
            }
        );
        assert_eq!(
            menu_command(&model, "Путь · Гибкая тропа"),
            ContextCommand::AttachNoteToPath {
                note_id: note_2.clone(),
                path_id: way_flex.clone(),
            }
        );
        assert_eq!(
            menu_command(&model, "Группа · Северный путь"),
            ContextCommand::AttachNoteToGroup {
                note_id: note_2.clone(),
                group_id: grp_1.clone(),
            }
        );
        assert_eq!(
            menu_command(&model, "Старый перевал"),
            ContextCommand::AttachNote {
                note_id: note_2.clone(),
                location_id: loc_a.clone(),
            }
        );
        assert!(model.items.iter().all(|item| item.label != "Отвязать"));
        for label in [
            "Старый перевал",
            "Северная гавань",
            "Старый перевал · Северные ворота",
            "Северная гавань · Южные ворота",
            "Путь · Соляной тракт",
            "Группа · Северный путь",
        ] {
            let item = menu_item(&model, label);
            assert_eq!(item.kind, ContextMenuItemKind::Choice, "{label}");
            assert!(item.enabled, "{label}");
            assert!(!item.active, "{label}");
        }

        // Attached note: current target is active+disabled, detach and other targets enabled.
        let model = context_menu_for(
            &project,
            &ContextTarget::Note(note_1.clone()),
            &Selection::Note(note_1.clone()),
        );
        assert_eq!(
            menu_command(&model, "Отвязать"),
            ContextCommand::DetachNote(note_1.clone())
        );
        let current = menu_item(&model, "Старый перевал");
        assert!(current.active);
        assert!(!current.enabled);
        let other_location = menu_item(&model, "Северная гавань");
        assert!(!other_location.active);
        assert!(other_location.enabled);
        let anchor_choice = menu_item(&model, "Северная гавань · Рыночная площадь");
        assert_eq!(anchor_choice.kind, ContextMenuItemKind::Choice);
        assert!(anchor_choice.enabled);
        assert!(!anchor_choice.active);
        assert_eq!(
            anchor_choice.command,
            Some(ContextCommand::AttachNoteToAnchor {
                note_id: note_1.clone(),
                anchor_id: AnchorId::from("pin-c"),
            })
        );

        // Locked note disables every attachment item, including detach.
        let mut locked_project = project.clone();
        for note in &mut locked_project.notes {
            if note.id == note_2 {
                note.locked = true;
                note.attachment = Some(NoteAttachment::Anchor {
                    anchor_id: pin_a.clone(),
                    offset_x: 40.0,
                    offset_y: 30.0,
                });
            }
        }
        let locked_model = context_menu_for(
            &locked_project,
            &ContextTarget::Note(note_2.clone()),
            &Selection::Note(note_2.clone()),
        );
        for disabled in [
            "Отвязать",
            "Старый перевал",
            "Старый перевал · Северные ворота",
            "Старый перевал · Смотровая площадка",
            "Путь · Гибкая тропа",
            "Группа · Северный путь",
            "Редактировать заголовок",
            "Пергамент",
            "Удалить заметку",
        ] {
            let item = menu_item(&locked_model, disabled);
            assert!(
                !item.enabled,
                "locked note item {disabled} must be disabled"
            );
            assert!(!item.is_actionable());
        }
        assert!(menu_item(&locked_model, "Скрыть").enabled);
        assert_eq!(
            menu_command(&locked_model, "Разблокировать"),
            ContextCommand::SetNoteLocked(note_2.clone(), false)
        );
        let active = menu_item(&locked_model, "Старый перевал · Северные ворота");
        assert!(active.active);
        assert!(!active.enabled);

        // Execute attach commands through apply_context_command: correct enum + history.
        let mut tab = input_tab();
        let mut state = CanvasState::new();

        let model = context_menu_for(
            &tab.project,
            &ContextTarget::Note(note_2.clone()),
            &Selection::Note(note_2.clone()),
        );
        let outcome = apply_context_command(
            &mut tab,
            &mut state,
            viewport,
            menu_command(&model, "Старый перевал · Смотровая площадка"),
        );
        assert!(outcome.repaint);
        {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            assert_eq!((note.x, note.y), (420.0, 330.0));
            let Some(NoteAttachment::Anchor {
                anchor_id,
                offset_x,
                offset_y,
            }) = note.attachment.clone()
            else {
                panic!("expected Anchor attachment, got {:?}", note.attachment);
            };
            assert_eq!(anchor_id, pin_b);
            assert_close(offset_x, 420.0 - 270.0, 1e-3);
            assert_close(offset_y, 330.0 - 100.0, 1e-3);
        }
        assert_eq!(tab.history.undo_len(), 1);
        let model = context_menu_for(
            &tab.project,
            &ContextTarget::Note(note_2.clone()),
            &Selection::Note(note_2.clone()),
        );
        let active_anchor = menu_item(&model, "Старый перевал · Смотровая площадка");
        assert!(active_anchor.active);
        assert!(!active_anchor.enabled);
        assert_eq!(
            menu_command(&model, "Отвязать"),
            ContextCommand::DetachNote(note_2.clone())
        );

        // Path target.
        let outcome = apply_context_command(
            &mut tab,
            &mut state,
            viewport,
            menu_command(&model, "Путь · Гибкая тропа"),
        );
        assert!(outcome.repaint);
        {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            assert_eq!((note.x, note.y), (420.0, 330.0));
            assert_eq!(
                note.attachment,
                Some(NoteAttachment::Path {
                    path_id: way_flex.clone(),
                })
            );
        }
        assert_eq!(tab.history.undo_len(), 2);

        // Group target.
        let model = context_menu_for(
            &tab.project,
            &ContextTarget::Note(note_2.clone()),
            &Selection::Note(note_2.clone()),
        );
        let outcome = apply_context_command(
            &mut tab,
            &mut state,
            viewport,
            menu_command(&model, "Группа · Северный путь"),
        );
        assert!(outcome.repaint);
        {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            assert_eq!((note.x, note.y), (420.0, 330.0));
            assert_eq!(
                note.attachment,
                Some(NoteAttachment::Group {
                    group_id: grp_1.clone(),
                })
            );
        }
        assert_eq!(tab.history.undo_len(), 3);

        // Location target.
        let model = context_menu_for(
            &tab.project,
            &ContextTarget::Note(note_2.clone()),
            &Selection::Note(note_2.clone()),
        );
        let outcome = apply_context_command(
            &mut tab,
            &mut state,
            viewport,
            menu_command(&model, "Северная гавань"),
        );
        assert!(outcome.repaint);
        {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            assert_eq!((note.x, note.y), (420.0, 330.0));
            let Some(NoteAttachment::Location { location_id, u, v }) = note.attachment.clone()
            else {
                panic!("expected Location attachment");
            };
            assert_eq!(location_id, loc_b);
            assert_close(u, (420.0 - 700.0) / 300.0, 1e-3);
            assert_close(v, (330.0 - 40.0) / 200.0, 1e-3);
        }
        assert_eq!(tab.history.undo_len(), 4);

        // Detach keeps the note in place and clears the attachment.
        let model = context_menu_for(
            &tab.project,
            &ContextTarget::Note(note_2.clone()),
            &Selection::Note(note_2.clone()),
        );
        let outcome = apply_context_command(
            &mut tab,
            &mut state,
            viewport,
            menu_command(&model, "Отвязать"),
        );
        assert!(outcome.repaint);
        {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            assert_eq!((note.x, note.y), (420.0, 330.0));
            assert_eq!(note.attachment, None);
        }
        assert_eq!(tab.history.undo_len(), 5);

        // Locked note (via action) rejects attach and detach commands without repaint.
        assert!(actions::attach_note_to(
            &mut tab,
            &note_2,
            &actions::NoteTarget::Path(way_flex.clone()),
        ));
        assert!(actions::set_note_locked(&mut tab, &note_2, true));
        let before_lock_attachment = tab
            .project
            .notes
            .iter()
            .find(|n| n.id == note_2)
            .unwrap()
            .attachment
            .clone();
        let undo_before = tab.history.undo_len();
        let outcome = apply_context_command(
            &mut tab,
            &mut state,
            viewport,
            ContextCommand::AttachNoteToGroup {
                note_id: note_2.clone(),
                group_id: grp_1.clone(),
            },
        );
        assert!(!outcome.repaint);
        let outcome = apply_context_command(
            &mut tab,
            &mut state,
            viewport,
            ContextCommand::DetachNote(note_2.clone()),
        );
        assert!(!outcome.repaint);
        assert_eq!(
            tab.project
                .notes
                .iter()
                .find(|n| n.id == note_2)
                .unwrap()
                .attachment,
            before_lock_attachment
        );
        assert_eq!(tab.history.undo_len(), undo_before);
        // Lock guard also rejects direct attach_note_to on a locked note.
        assert!(!actions::attach_note_to(
            &mut tab,
            &note_2,
            &actions::NoteTarget::Anchor(pin_a.clone()),
        ));
    }

    #[test]
    fn note_drag_updates_location_uv_and_anchor_offset_while_path_group_links_stay() {
        let note_2 = NoteId::from("note-2");
        let loc_a = LocationId::from("loc-a");
        let pin_a = AnchorId::from("pin-a");
        let way_curved = PathId::from("way-curved");
        let grp_1 = GroupId::from("grp-1");

        let drag_note = |tab: &mut AtlasTab, state: &mut CanvasState| {
            let outcome = press_world(tab, state, [470.0, 380.0], SelectModifiers::NONE);
            assert!(outcome.repaint);
            assert_eq!(tab.selection, Selection::Note(note_2.clone()));
            let outcome = drag_world(tab, state, [510.0, 410.0], SelectModifiers::NONE);
            assert!(outcome.repaint);
            let outcome = release_world(tab, state, [510.0, 410.0], SelectModifiers::NONE);
            assert!(outcome.repaint);
        };

        // Location attachment: note drag recomputes normalized u/v.
        let mut tab = input_tab();
        assert!(actions::attach_note_to(
            &mut tab,
            &note_2,
            &actions::NoteTarget::Location(loc_a.clone()),
        ));
        let mut state = CanvasState::new();
        drag_note(&mut tab, &mut state);
        {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            assert_eq!((note.x, note.y), (460.0, 360.0));
            let Some(NoteAttachment::Location { location_id, u, v }) = note.attachment.clone()
            else {
                panic!("expected Location attachment");
            };
            assert_eq!(location_id, loc_a);
            assert_close(u, 460.0 / 300.0, 1e-3);
            assert_close(v, 360.0 / 200.0, 1e-3);
        }
        assert_eq!(tab.history.undo_len(), 2, "attach + drag");
        assert!(tab.undo());
        {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            assert_eq!((note.x, note.y), (420.0, 330.0));
            let Some(NoteAttachment::Location { u, v, .. }) = note.attachment.clone() else {
                panic!("expected Location attachment");
            };
            assert_close(u, 420.0 / 300.0, 1e-3);
            assert_close(v, 330.0 / 200.0, 1e-3);
        }

        // Anchor attachment: note drag recomputes world offset from the anchor.
        let mut tab = input_tab();
        assert!(actions::attach_note_to(
            &mut tab,
            &note_2,
            &actions::NoteTarget::Anchor(pin_a.clone()),
        ));
        let mut state = CanvasState::new();
        drag_note(&mut tab, &mut state);
        {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            assert_eq!((note.x, note.y), (460.0, 360.0));
            let Some(NoteAttachment::Anchor {
                anchor_id,
                offset_x,
                offset_y,
            }) = note.attachment.clone()
            else {
                panic!("expected Anchor attachment");
            };
            assert_eq!(anchor_id, pin_a);
            assert_close(offset_x, 460.0 - 60.0, 1e-3);
            assert_close(offset_y, 360.0 - 40.0, 1e-3);
        }
        assert_eq!(tab.history.undo_len(), 2);
        assert!(tab.undo());
        {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            assert_eq!((note.x, note.y), (420.0, 330.0));
            let Some(NoteAttachment::Anchor {
                offset_x, offset_y, ..
            }) = note.attachment.clone()
            else {
                panic!("expected Anchor attachment");
            };
            assert_close(offset_x, 420.0 - 60.0, 1e-3);
            assert_close(offset_y, 330.0 - 40.0, 1e-3);
        }

        // Path/Group references: note drag moves the card, the link itself is unchanged.
        for target in [
            actions::NoteTarget::Path(way_curved.clone()),
            actions::NoteTarget::Group(grp_1.clone()),
        ] {
            let mut tab = input_tab();
            assert!(actions::attach_note_to(&mut tab, &note_2, &target));
            let link = tab
                .project
                .notes
                .iter()
                .find(|n| n.id == note_2)
                .unwrap()
                .attachment
                .clone()
                .expect("attachment");
            let mut state = CanvasState::new();
            drag_note(&mut tab, &mut state);
            {
                let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
                assert_eq!((note.x, note.y), (460.0, 360.0));
                assert_eq!(note.attachment, Some(link.clone()));
            }
            release_world(&mut tab, &mut state, [510.0, 410.0], SelectModifiers::NONE);
            assert_eq!(tab.history.undo_len(), 2);
        }

        // Anchor-attached note follows the anchor when the anchor is dragged live.
        let mut tab = input_tab();
        assert!(actions::attach_note_to(
            &mut tab,
            &note_2,
            &actions::NoteTarget::Anchor(pin_a.clone()),
        ));
        let mut state = CanvasState::new();
        press_world(&mut tab, &mut state, [60.0, 40.0], SelectModifiers::NONE);
        assert!(matches!(
            tab.drag.as_ref().map(|session| &session.kind),
            Some(DragKind::Anchor { anchor_id, .. }) if anchor_id == &pin_a
        ));
        drag_world(&mut tab, &mut state, [150.0, 90.0], SelectModifiers::NONE);
        {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            assert_close(note.x, 150.0 + 360.0, 1e-3);
            assert_close(note.y, 90.0 + 290.0, 1e-3);
            let Some(NoteAttachment::Anchor {
                offset_x, offset_y, ..
            }) = note.attachment.clone()
            else {
                panic!("expected Anchor attachment");
            };
            assert_close(offset_x, 360.0, 1e-3);
            assert_close(offset_y, 290.0, 1e-3);
        }
        release_world(&mut tab, &mut state, [150.0, 90.0], SelectModifiers::NONE);
        assert_eq!(tab.history.undo_len(), 2);
        assert!(tab.undo());
        {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            assert_eq!((note.x, note.y), (420.0, 330.0));
        }

        // Anchor-attached note follows its location when the group moves the location.
        let mut tab = input_tab();
        assert!(actions::attach_note_to(
            &mut tab,
            &note_2,
            &actions::NoteTarget::Anchor(pin_a.clone()),
        ));
        let mut state = CanvasState::new();
        press_world(&mut tab, &mut state, [100.0, 110.0], SelectModifiers::NONE);
        assert_eq!(tab.selection, Selection::Group(grp_1.clone()));
        drag_world(&mut tab, &mut state, [130.0, 130.0], SelectModifiers::NONE);
        {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            assert_close(note.x, 450.0, 1e-3);
            assert_close(note.y, 350.0, 1e-3);
            let Some(NoteAttachment::Anchor {
                offset_x, offset_y, ..
            }) = note.attachment.clone()
            else {
                panic!("expected Anchor attachment");
            };
            assert_close(offset_x, 360.0, 1e-3);
            assert_close(offset_y, 290.0, 1e-3);
        }
        release_world(&mut tab, &mut state, [130.0, 130.0], SelectModifiers::NONE);
        assert_eq!(tab.history.undo_len(), 2);
        assert!(tab.undo());
        {
            let note = tab.project.notes.iter().find(|n| n.id == note_2).unwrap();
            assert_eq!((note.x, note.y), (420.0, 330.0));
        }
    }

    fn shape_text_indices(shapes: &[ClippedShape], text: &str) -> Vec<usize> {
        shapes
            .iter()
            .enumerate()
            .filter(|(_, clipped)| {
                let mut found = false;
                visit_shapes(&clipped.shape, &mut |shape| {
                    if let egui::Shape::Text(shape) = shape
                        && shape.galley.text() == text
                    {
                        found = true;
                    }
                });
                found
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn shape_match_indices(
        shapes: &[ClippedShape],
        pred: &dyn Fn(&egui::Shape) -> bool,
    ) -> Vec<usize> {
        shapes
            .iter()
            .enumerate()
            .filter(|(_, clipped)| {
                let mut found = false;
                visit_shapes(&clipped.shape, &mut |shape| {
                    if pred(shape) {
                        found = true;
                    }
                });
                found
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// Регрессия: линия-указатель заметки должна рисоваться поверх всех объектов
    /// z-порядка (карточек/подписей локаций, заметок, путей и подписей путей) и
    /// под верхним оверлеем (маркерами/именами якорей, ручками).
    #[test]
    fn note_leader_line_is_layered_above_z_order_objects_and_below_overlay() {
        let ctx = headless_ctx();
        let viewport = input_viewport();
        let pin_a = AnchorId::from("pin-a");
        let pin_b = AnchorId::from("pin-b");
        let loc_a = Location {
            id: LocationId::from("loc-a"),
            title: "Барьер".to_owned(),
            description: "Описание".to_owned(),
            image: AssetId::from("asset-a"),
            x: 200.0,
            y: 100.0,
            width: 300.0,
            aspect: 1.5,
            anchors: vec![Anchor {
                id: pin_a.clone(),
                name: "Цель".to_owned(),
                u: 0.9,
                v: 0.5,
                size: None,
            }],
            z_index: 0,
            group_id: None,
            hidden: false,
            locked: false,
        };
        let loc_b = Location {
            id: LocationId::from("loc-b"),
            title: "Исток".to_owned(),
            description: String::new(),
            image: AssetId::from("asset-b"),
            x: 760.0,
            y: 100.0,
            width: 300.0,
            aspect: 1.5,
            anchors: vec![Anchor {
                id: pin_b.clone(),
                name: "Старт".to_owned(),
                u: 0.1,
                v: 0.5,
                size: None,
            }],
            z_index: 0,
            group_id: None,
            hidden: false,
            locked: false,
        };
        let path = Path {
            id: PathId::from("way-layer"),
            from: pin_b.clone(),
            to: pin_a.clone(),
            name: "Трасса".to_owned(),
            duration: "9 часов".to_owned(),
            travel_hours: 9.0,
            kind: PathKind::Road,
            shape: PathShape::Curved,
            routing: PathRouting::Over,
            bidirectional: false,
            bend: 0.0,
            waypoints: Vec::new(),
            description: String::new(),
            z_index: DEFAULT_PATH_Z,
            hidden: false,
            locked: false,
        };
        let note = Note {
            id: NoteId::from("note-leader"),
            x: 20.0,
            y: 160.0,
            width: NOTE_DEFAULT_WIDTH,
            height: None,
            tone: NoteTone::Parchment,
            title: "Заметка-указатель".to_owned(),
            text: "Текст заметки.".to_owned(),
            z_index: 0,
            group_id: None,
            attachment: Some(NoteAttachment::Anchor {
                anchor_id: pin_a.clone(),
                offset_x: -450.0,
                offset_y: -40.0,
            }),
            hidden: false,
            locked: false,
        };
        let project = Project {
            title: "Слой указателя".to_owned(),
            locations: vec![loc_a.clone(), loc_b],
            paths: vec![path],
            notes: vec![note],
            groups: Vec::new(),
        };
        let p = palette::palette();
        let base_line = p.accent.gamma_multiply(0.65);
        let mut overlay = CanvasOverlay::new();
        overlay.selected_locations.insert(loc_a.id.clone());
        overlay.show_resize_handles = true;
        let (info, shapes) = frame_shapes_named(&ctx, viewport, &project, false, true, &overlay);
        assert_eq!(info.notes_drawn, 1);
        assert_eq!(info.paths_drawn, 1);
        assert_eq!(info.anchors_drawn, 2);
        assert_eq!(info.anchor_names_drawn, 2);

        // Линия-указатель действительно пересекает карточку локации-барьера.
        let segments = line_segments_of_color(&shapes, base_line);
        assert_eq!(segments.len(), 1, "expected exactly one note leader line");
        let [from, to] = segments[0];
        let target = pos2(470.0, 200.0);
        assert!(
            (from - target).length() <= 1e-2 || (to - target).length() <= 1e-2,
            "leader must end at the anchor target: {from:?} -> {to:?}"
        );
        let mid = from + (to - from) * 0.5;
        let card = crate::geometry::location_card_rect(&loc_a);
        assert!(
            card.contains([mid.x, mid.y]),
            "leader midpoint {mid:?} must lie over the location card {card:?}"
        );

        let check_order = |shapes: &[ClippedShape]| -> Result<(), String> {
            let leaders = shape_match_indices(shapes, &|shape| {
                matches!(
                    shape,
                    egui::Shape::LineSegment { stroke, .. } if stroke.color == base_line
                )
            });
            if leaders.len() != 1 {
                return Err(format!("expected one leader shape, got {leaders:?}"));
            }
            let leader = leaders[0];
            // Object signatures include the last drawn shapes of each z-order object:
            // location description, note footer, path label duration (path has z=5 and
            // is drawn last in the z-order loop).
            for (label, text) in [
                ("location title", "Барьер"),
                ("location description", "Описание"),
                ("note title", "Заметка-указатель"),
                ("note footer", "Барьер · Цель"),
                ("path name", "Трасса"),
                ("path duration", "9 часов"),
            ] {
                let indices = shape_text_indices(shapes, text);
                let last = indices
                    .iter()
                    .max()
                    .copied()
                    .ok_or_else(|| format!("missing {label} text {text:?}"))?;
                if leader <= last {
                    return Err(format!(
                        "leader shape {leader} must be drawn after {label} shape {last}"
                    ));
                }
            }
            // Overlay signatures: anchor markers, anchor name plaques and resize handles.
            let markers = shape_match_indices(
                shapes,
                &|shape| matches!(shape, egui::Shape::Circle(circle) if circle.fill == p.anchor_bg),
            );
            let first_marker = markers
                .iter()
                .min()
                .copied()
                .ok_or_else(|| "missing anchor markers".to_owned())?;
            if leader >= first_marker {
                return Err(format!(
                    "leader shape {leader} must be below anchor markers starting at {first_marker}"
                ));
            }
            for name in ["Цель", "Старт"] {
                let first_name = shape_text_indices(shapes, name)
                    .into_iter()
                    .min()
                    .ok_or_else(|| format!("missing anchor name {name:?}"))?;
                if leader >= first_name {
                    return Err(format!(
                        "leader shape {leader} must be below anchor name {name:?} at {first_name}"
                    ));
                }
            }
            let handles = shape_match_indices(
                shapes,
                &|shape| matches!(shape, egui::Shape::Rect(rect) if rect.fill == p.resize_bg),
            );
            if handles.len() != 1 {
                return Err(format!(
                    "expected one location resize handle, got {handles:?}"
                ));
            }
            if leader >= handles[0] {
                return Err(format!(
                    "leader shape {leader} must be below resize handle shape {}",
                    handles[0]
                ));
            }
            Ok(())
        };
        check_order(&shapes).expect("leader must be above z-order objects and below overlay");

        // Logic check against the old buggy order: leader drawn before the z-order
        // loop (simulated by moving its shape to the front) must be rejected.
        let leader_index = shape_match_indices(&shapes, &|shape| {
            matches!(
                shape,
                egui::Shape::LineSegment { stroke, .. } if stroke.color == base_line
            )
        })[0];
        let mut old_order = shapes.clone();
        let leader_shape = old_order.remove(leader_index);
        old_order.insert(0, leader_shape);
        let old_result = check_order(&old_order);
        assert!(
            old_result.is_err(),
            "order check must fail when the leader is drawn before z-order objects"
        );
        assert!(
            old_result.unwrap_err().contains("must be drawn after"),
            "old-order failure must point at missing object layering"
        );
    }
}
