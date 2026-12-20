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
        bend,
        waypoints: Vec::new(),
        description: String::new(),
        z_index,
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
                tone: NoteTone::Parchment,
                title: "Слух из таверны".to_owned(),
                text: "На перевале снова видели огни.".to_owned(),
                z_index: 0,
                group_id: Some(group_id.clone()),
                attachment: Some(NoteAttachment {
                    location_id: LocationId::from("loc-a"),
                    u: 0.1,
                    v: 0.1,
                }),
            },
            Note {
                id: NoteId::from("note-2"),
                x: 420.0,
                y: 330.0,
                tone: NoteTone::Ink,
                title: "Тайна обсерватории".to_owned(),
                text: "Астроном не отвечает на письма.".to_owned(),
                z_index: 0,
                group_id: None,
                attachment: None,
            },
        ],
        groups: vec![Group {
            id: group_id,
            name: "Северный путь".to_owned(),
            color: GroupColor::Gold,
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
    let kicker = TextRole::NoteKicker.style();
    assert_eq!(kicker.role, FontRole::SansBold);
    assert_eq!(kicker.base_size, 9.0);
    assert!(kicker.uppercase);
    let note_title = TextRole::NoteTitle.style();
    assert_eq!(note_title.role, FontRole::SerifBold);
    assert_eq!(note_title.base_size, 16.5);
    let body = TextRole::NoteBody.style();
    assert_eq!(body.role, FontRole::Sans);
    assert_eq!(body.base_size, 12.0);
    assert_eq!(TextRole::NoteFooter.style().role, FontRole::SansBold);
    let path_name = TextRole::PathName.style();
    assert_eq!(path_name.role, FontRole::SansBold);
    assert_eq!(path_name.base_size, 12.0);
    assert_eq!(TextRole::PathDuration.style().base_size, 12.0);
    let group = TextRole::GroupLabel.style();
    assert_eq!(group.role, FontRole::SansBold);
    assert_eq!(group.base_size, 10.0);
    assert!(group.uppercase);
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

        let upper = layout_text(
            ui.ctx(),
            "Атлас",
            TextRole::GroupLabel.style(),
            1.0,
            Color32::WHITE,
            TextWrap::none(),
        );
        assert_eq!(upper.text(), "АТЛАС");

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
