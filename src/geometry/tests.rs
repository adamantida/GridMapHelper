//! Модульные тесты геометрии (Tasks 3–4): камера, якоря, базовая кривая,
//! формы путей, обход, подписи и hit-test.

use crate::geometry::*;
use crate::model::*;

const EPS: f32 = 1.0e-3;

fn assert_close(actual: f32, expected: f32, eps: f32, context: &str) {
    assert!(
        (actual - expected).abs() <= eps,
        "{context}: expected {expected}, got {actual} (tolerance {eps})"
    );
}

fn assert_point_close(actual: [f32; 2], expected: [f32; 2], eps: f32, context: &str) {
    assert_close(actual[0], expected[0], eps, &format!("{context} (x)"));
    assert_close(actual[1], expected[1], eps, &format!("{context} (y)"));
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn anchor(id: &str, u: f32, v: f32) -> Anchor {
    Anchor {
        id: AnchorId::from(id),
        name: id.to_owned(),
        u,
        v,
        size: None,
    }
}

fn location(id: &str, x: f32, y: f32, width: f32, aspect: f32, anchors: Vec<Anchor>) -> Location {
    Location {
        id: LocationId::from(id),
        title: id.to_owned(),
        description: String::new(),
        image: AssetId::from(format!("asset-{id}")),
        x,
        y,
        width,
        aspect,
        anchors,
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
        hidden: false,
        locked: false,
    }
}

fn path(id: &str, from: &str, to: &str) -> Path {
    Path {
        id: PathId::from(id),
        from: AnchorId::from(from),
        to: AnchorId::from(to),
        name: id.to_owned(),
        duration: String::new(),
        travel_hours: DEFAULT_TRAVEL_HOURS,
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
    }
}

fn shaped_path(id: &str, from: &str, to: &str, shape: PathShape, routing: PathRouting) -> Path {
    let mut result = path(id, from, to);
    result.shape = shape;
    result.routing = routing;
    result
}

fn note(id: &str, x: f32, y: f32, text: &str, z_index: i32) -> Note {
    Note {
        id: NoteId::from(id),
        x,
        y,
        width: NOTE_DEFAULT_WIDTH,
        height: None,
        tone: NoteTone::Parchment,
        title: id.to_owned(),
        text: text.to_owned(),
        z_index,
        group_id: None,
        attachment: None,
        hidden: false,
        locked: false,
    }
}

fn project(locations: Vec<Location>, paths: Vec<Path>, notes: Vec<Note>) -> Project {
    Project {
        title: "Тестовый атлас".to_owned(),
        locations,
        paths,
        notes,
        groups: Vec::new(),
    }
}

fn strictly_inside(rect: &Rect, point: [f32; 2]) -> bool {
    let inset = 1.0e-3;
    point[0] > rect.x + inset
        && point[0] < rect.right() - inset
        && point[1] > rect.y + inset
        && point[1] < rect.bottom() - inset
}

fn assert_samples_outside(geometry: &PathGeometry, expanded: &[Rect]) {
    let samples = geometry.sample(2.0);
    assert!(samples.len() >= 2, "geometry must produce samples");
    for point in &samples {
        for rect in expanded {
            assert!(
                !strictly_inside(rect, *point),
                "sample {point:?} enters expanded obstacle {rect:?}"
            );
        }
    }
    for pair in samples.windows(2) {
        assert!(
            dist(pair[0], pair[1]) <= 2.0 + EPS,
            "sampling step must not exceed 2 px"
        );
    }
}

/// Четыре карточки 160×100 в вершинах прямоугольника, две горизонтальные дороги,
/// заметка в стороне и путь с несуществующим якорем.
fn label_project() -> Project {
    let mut upper = path("way-ab", "pin-a-out", "pin-b-in");
    upper.bend = DEFAULT_BEND;
    let broken = path("way-broken", "pin-a-out", "pin-ghost");
    let lower = path("way-cd", "pin-c-out", "pin-d-in");
    project(
        vec![
            location(
                "loc-a",
                0.0,
                0.0,
                160.0,
                1.6,
                vec![anchor("pin-a-out", 1.0, 0.5)],
            ),
            location(
                "loc-b",
                420.0,
                0.0,
                160.0,
                1.6,
                vec![anchor("pin-b-in", 0.0, 0.5)],
            ),
            location(
                "loc-c",
                0.0,
                300.0,
                160.0,
                1.6,
                vec![anchor("pin-c-out", 1.0, 0.5)],
            ),
            location(
                "loc-d",
                420.0,
                300.0,
                160.0,
                1.6,
                vec![anchor("pin-d-in", 0.0, 0.5)],
            ),
        ],
        vec![upper, broken, lower],
        vec![note("note-a", 280.0, 140.0, "Заметка на полпути", 0)],
    )
}

/// Две локации и Flex-путь по умолчанию: якорь `pin-wp` совпадает с первым
/// waypoint, `pin-corner` — с ручкой ресайза `loc-base`.
fn hit_project() -> Project {
    project(
        vec![
            location(
                "loc-base",
                100.0,
                100.0,
                200.0,
                2.0,
                vec![
                    anchor("pin-base", 0.5, 0.5),
                    anchor("pin-corner", 1.0, 1.0),
                    anchor("pin-wp", 5.0 / 6.0, 0.74),
                ],
            ),
            location(
                "loc-other",
                400.0,
                100.0,
                200.0,
                2.0,
                vec![
                    anchor("pin-other-a", 0.0, 0.5),
                    anchor("pin-other-b", 0.5, 0.5),
                ],
            ),
        ],
        vec![shaped_path(
            "way-flex",
            "pin-base",
            "pin-other-a",
            PathShape::Flex,
            PathRouting::Over,
        )],
        Vec::new(),
    )
}

/// Две локации с прямой Angular-дорогой и заметкой, перекрывающей путь в точке [240, 150].
fn z_project() -> Project {
    project(
        vec![
            location(
                "loc-a",
                100.0,
                100.0,
                200.0,
                2.0,
                vec![anchor("pin-a", 0.5, 0.5)],
            ),
            location(
                "loc-b",
                500.0,
                100.0,
                200.0,
                2.0,
                vec![anchor("pin-b", 0.5, 0.5)],
            ),
        ],
        vec![shaped_path(
            "way-line",
            "pin-a",
            "pin-b",
            PathShape::Angular,
            PathRouting::Over,
        )],
        vec![note(
            "note-a",
            220.0,
            130.0,
            "Заметка в точке пересечения",
            0,
        )],
    )
}

// ---------------------------------------------------------------------------
// Константы и камера
// ---------------------------------------------------------------------------

#[test]
fn geometry_constants_match_the_contract() {
    assert_eq!(FRAME_PAD, 7.0);
    assert_eq!(ARROW_GAP, 14.0);
    assert_eq!(ROUTE_CLEARANCE, 18.0);
    assert_eq!(CURVE_CORNER_RADIUS, 32.0);
    assert_eq!(FLEX_CORNER_RADIUS, 22.0);
    assert_eq!(PATH_HIT_TOLERANCE, 10.0);
    assert_eq!(DEFAULT_BEND, 0.16);
    assert_eq!(ROAD_BEND_SCALE, 210.0);
    assert_eq!(MIN_BEND, -0.6);
    assert_eq!(MAX_BEND, 0.6);
    assert_eq!(MIN_ZOOM, 0.35);
    assert_eq!(MAX_ZOOM, 2.2);
    assert_eq!(DEFAULT_ZOOM, 1.0);
    assert_eq!(FIT_MAX_ZOOM, 1.04);
}

#[test]
fn camera_world_screen_roundtrip_at_zoom_levels() {
    let worlds = [
        [-600.0, -250.0],
        [0.0, 0.0],
        [372.0, 517.25],
        [1440.0, -900.0],
    ];
    for zoom in [MIN_ZOOM, 1.0, MAX_ZOOM] {
        let camera = Camera::new(123.5, -42.25, zoom);
        for world in worlds {
            let screen = camera.world_to_screen(world);
            assert_point_close(
                screen,
                [world[0] * zoom + 123.5, world[1] * zoom - 42.25],
                1.0e-3,
                "world_to_screen formula",
            );
            let restored = camera.screen_to_world(screen);
            assert_point_close(
                restored,
                world,
                1.0e-2,
                "screen_to_world must invert world_to_screen",
            );
        }
    }
}

#[test]
fn camera_zoom_at_keeps_world_point_under_cursor() {
    let mut camera = Camera::new(100.0, 50.0, 1.0);
    let cursor = [400.0, 300.0];
    let before = camera.screen_to_world(cursor);
    let actual = camera.zoom_at(cursor, 1.25);
    assert_close(actual, 1.25, 1.0e-6, "zoom_at returns the actual zoom");
    assert_close(camera.zoom, 1.25, 1.0e-6, "zoom is updated");
    let after = camera.screen_to_world(cursor);
    assert_point_close(
        after,
        before,
        1.0e-3,
        "world point under cursor stays fixed",
    );
    assert_point_close(
        camera.world_to_screen(before),
        cursor,
        1.0e-3,
        "cursor maps to the same world point",
    );
}

#[test]
fn camera_zoom_clamps_to_limits_and_keeps_anchor() {
    let cursor = [250.0, 180.0];
    let mut camera = Camera::new(-30.0, 75.0, 1.0);
    let anchor_world = camera.screen_to_world(cursor);

    assert_close(
        camera.zoom_at(cursor, 100.0),
        MAX_ZOOM,
        1.0e-6,
        "upper clamp",
    );
    assert_close(camera.zoom, MAX_ZOOM, 1.0e-6, "zoom equals MAX_ZOOM");
    assert_point_close(
        camera.screen_to_world(cursor),
        anchor_world,
        1.0e-2,
        "anchor preserved at max zoom",
    );
    assert_close(
        camera.zoom_at(cursor, 0.0001),
        MIN_ZOOM,
        1.0e-6,
        "lower clamp",
    );
    assert_point_close(
        camera.screen_to_world(cursor),
        anchor_world,
        1.0e-2,
        "anchor preserved at min zoom",
    );
    assert_close(
        camera.zoom_to(cursor, 9.0),
        MAX_ZOOM,
        1.0e-6,
        "zoom_to upper clamp",
    );
    assert_point_close(
        camera.screen_to_world(cursor),
        anchor_world,
        1.0e-2,
        "zoom_to keeps anchor at max zoom",
    );
    assert_close(
        camera.zoom_to(cursor, 0.01),
        MIN_ZOOM,
        1.0e-6,
        "zoom_to lower clamp",
    );
    assert_point_close(
        camera.screen_to_world(cursor),
        anchor_world,
        1.0e-2,
        "zoom_to keeps anchor at min zoom",
    );
    assert_close(
        camera.zoom_to(cursor, f32::NAN),
        DEFAULT_ZOOM,
        1.0e-6,
        "NaN zoom falls back to DEFAULT_ZOOM",
    );
    assert_point_close(
        camera.screen_to_world(cursor),
        anchor_world,
        1.0e-2,
        "fallback zoom keeps anchor",
    );
}

#[test]
fn camera_zoom_at_ignores_invalid_factors() {
    let original = Camera::new(10.0, 20.0, 1.4);
    let mut camera = original;
    for factor in [0.0, -0.5, f32::NAN, f32::INFINITY] {
        assert_close(
            camera.zoom_at([50.0, 60.0], factor),
            1.4,
            1.0e-6,
            "invalid factor is ignored",
        );
        assert_eq!(camera, original);
    }
}

#[test]
fn clamp_zoom_and_wheel_factor_handle_bounds_and_non_finite_values() {
    assert_close(clamp_zoom(0.1), MIN_ZOOM, 1.0e-6, "low clamps to MIN_ZOOM");
    assert_close(
        clamp_zoom(10.0),
        MAX_ZOOM,
        1.0e-6,
        "high clamps to MAX_ZOOM",
    );
    assert_close(clamp_zoom(1.3), 1.3, 1.0e-6, "in-range zoom is unchanged");
    assert_close(clamp_zoom(f32::NAN), DEFAULT_ZOOM, 1.0e-6, "NaN falls back");
    assert_close(
        clamp_zoom(f32::INFINITY),
        DEFAULT_ZOOM,
        1.0e-6,
        "+inf falls back",
    );
    assert_close(
        wheel_zoom_factor(0.0),
        1.0,
        1.0e-6,
        "zero scroll does not zoom",
    );
    assert!(
        wheel_zoom_factor(100.0) > 1.0,
        "positive scroll (wheel up) zooms in"
    );
    assert!(
        wheel_zoom_factor(-100.0) < 1.0,
        "negative scroll (wheel down) zooms out"
    );
    assert_close(
        wheel_zoom_factor(f32::NAN),
        1.0,
        1.0e-6,
        "NaN scroll is ignored",
    );
}

#[test]
fn camera_pan_by_shifts_world_on_screen() {
    let mut camera = Camera::new(10.0, 20.0, 1.5);
    let world = [40.0, -30.0];
    let before = camera.world_to_screen(world);
    camera.pan_by([30.0, -15.0]);
    assert_eq!(camera.zoom, 1.5);
    assert_point_close(
        camera.world_to_screen(world),
        [before[0] + 30.0, before[1] - 15.0],
        1.0e-4,
        "pan shifts the screen position by the delta",
    );
    assert_point_close(
        camera.screen_to_world([before[0] + 30.0, before[1] - 15.0]),
        world,
        1.0e-3,
        "pan keeps the world point under the shifted screen point",
    );
}

#[test]
fn fit_view_centers_bounds_for_wide_and_narrow_viewports() {
    // Широкая область 1200×800 (> FIT_WIDE_VIEWPORT_MIN_WIDTH = 700).
    let bounds = Rect::new(-600.0, -250.0, 1200.0, 700.0);
    let viewport = [1200.0, 800.0];
    let mut camera = Camera::new(999.0, -999.0, 2.0);
    camera.fit_view(bounds, viewport);
    let avail_w = viewport[0] - FIT_INSET_LEFT_WIDE - FIT_INSET_RIGHT_WIDE;
    let avail_h = viewport[1] - FIT_INSET_TOP - FIT_INSET_BOTTOM;
    let expected_zoom = (avail_w / bounds.width)
        .min(avail_h / bounds.height)
        .min(FIT_MAX_ZOOM)
        .clamp(MIN_ZOOM, MAX_ZOOM);
    assert_close(camera.zoom, expected_zoom, 1.0e-5, "wide fit zoom");
    assert_point_close(
        camera.world_to_screen(bounds.center()),
        [
            FIT_INSET_LEFT_WIDE + avail_w * 0.5,
            FIT_INSET_TOP + avail_h * 0.5,
        ],
        1.0e-2,
        "bounds center lands in the available center (wide)",
    );
    let top_left = camera.world_to_screen(bounds.min());
    let bottom_right = camera.world_to_screen(bounds.max());
    assert!(top_left[0] >= FIT_INSET_LEFT_WIDE - 1.0e-2);
    assert!(top_left[1] >= FIT_INSET_TOP - 1.0e-2);
    assert!(bottom_right[0] <= viewport[0] - FIT_INSET_RIGHT_WIDE + 1.0e-2);
    assert!(bottom_right[1] <= viewport[1] - FIT_INSET_BOTTOM + 1.0e-2);

    // Узкая область 600×500 (<= 700) использует узкие отступы.
    let narrow_bounds = Rect::new(0.0, 0.0, 1000.0, 800.0);
    let narrow_viewport = [600.0, 500.0];
    let mut narrow = Camera::new(-50.0, 70.0, 0.5);
    narrow.fit_view(narrow_bounds, narrow_viewport);
    let narrow_avail_w = narrow_viewport[0] - FIT_INSET_LEFT_NARROW - FIT_INSET_RIGHT_NARROW;
    let narrow_avail_h = narrow_viewport[1] - FIT_INSET_TOP - FIT_INSET_BOTTOM;
    let narrow_zoom = (narrow_avail_w / narrow_bounds.width)
        .min(narrow_avail_h / narrow_bounds.height)
        .min(FIT_MAX_ZOOM)
        .clamp(MIN_ZOOM, MAX_ZOOM);
    assert_close(narrow.zoom, narrow_zoom, 1.0e-5, "narrow fit zoom");
    assert_point_close(
        narrow.world_to_screen(narrow_bounds.center()),
        [
            FIT_INSET_LEFT_NARROW + narrow_avail_w * 0.5,
            FIT_INSET_TOP + narrow_avail_h * 0.5,
        ],
        1.0e-2,
        "bounds center lands in the available center (narrow)",
    );
}

#[test]
fn fit_view_clamps_zoom_and_respects_min_available_area() {
    let mut camera = Camera::new(0.0, 0.0, 1.0);
    camera.fit_view(
        Rect::new(0.0, 0.0, 1_000_000.0, 1_000_000.0),
        [1200.0, 800.0],
    );
    assert_close(
        camera.zoom,
        MIN_ZOOM,
        1.0e-6,
        "huge bounds clamp to MIN_ZOOM",
    );
    camera.fit_view(Rect::new(0.0, 0.0, 10.0, 10.0), [1200.0, 800.0]);
    assert_close(
        camera.zoom,
        FIT_MAX_ZOOM,
        1.0e-6,
        "tiny bounds cap at FIT_MAX_ZOOM",
    );
    // Область 100×100: доступная площадь упирается в минимумы 180×140.
    camera.fit_view(Rect::new(0.0, 0.0, 360.0, 280.0), [100.0, 100.0]);
    assert_close(
        camera.zoom,
        0.5,
        1.0e-6,
        "minimum available area 180×140 drives zoom",
    );
    assert_eq!(FIT_MIN_AVAIL_WIDTH, 180.0);
    assert_eq!(FIT_MIN_AVAIL_HEIGHT, 140.0);
}

#[test]
fn fit_view_centers_empty_atlas() {
    let mut camera = Camera::new(50.0, 60.0, 2.0);
    camera.fit_view(Rect::default(), [1200.0, 800.0]);
    assert_eq!(camera, Camera::new(600.0, 400.0, DEFAULT_ZOOM));

    let mut zero_viewport = Camera::new(50.0, 60.0, 2.0);
    zero_viewport.fit_view(Rect::new(0.0, 0.0, 400.0, 300.0), [0.0, 0.0]);
    assert_eq!(zero_viewport, Camera::new(0.0, 0.0, DEFAULT_ZOOM));

    let mut zero_width = Camera::new(50.0, 60.0, 2.0);
    zero_width.fit_view(Rect::new(10.0, 20.0, 0.0, 50.0), [800.0, 600.0]);
    assert_eq!(zero_width, Camera::new(400.0, 300.0, DEFAULT_ZOOM));
}

#[test]
fn camera_viewport_roundtrip_and_zoom_clamp() {
    let viewport = Viewport {
        x: 644.97,
        y: 290.48,
        zoom: 0.8159,
    };
    let camera = Camera::from_viewport(&viewport);
    assert_eq!(camera, Camera::new(644.97, 290.48, 0.8159));
    assert_eq!(camera.to_viewport(), viewport);
    assert_eq!(Viewport::from(camera), viewport);
    assert_eq!(Camera::from(&viewport), camera);

    let high = Camera::from_viewport(&Viewport {
        x: 1.0,
        y: 2.0,
        zoom: 99.0,
    });
    assert_eq!(high.zoom, MAX_ZOOM);
    let low = Camera::from_viewport(&Viewport {
        x: 1.0,
        y: 2.0,
        zoom: 0.001,
    });
    assert_eq!(low.zoom, MIN_ZOOM);
}

// ---------------------------------------------------------------------------
// Rect, изгиб, кривая, наконечник, якоря и заметки
// ---------------------------------------------------------------------------

#[test]
fn rect_helpers_cover_geometry_contract() {
    let rect = Rect::new(10.0, 20.0, 100.0, 50.0);
    assert_eq!(rect.min(), [10.0, 20.0]);
    assert_eq!(rect.max(), [110.0, 70.0]);
    assert_eq!(rect.center(), [60.0, 45.0]);
    assert_eq!(rect.right(), 110.0);
    assert_eq!(rect.bottom(), 70.0);
    assert_eq!(Rect::from_min_max([10.0, 20.0], [110.0, 70.0]), rect);
    assert_eq!(Rect::from_center([60.0, 45.0], [100.0, 50.0]), rect);
    assert_eq!(rect.inflate(7.0), Rect::new(3.0, 13.0, 114.0, 64.0));
    let union = Rect::new(0.0, 0.0, 20.0, 20.0).union(&Rect::new(50.0, -10.0, 10.0, 10.0));
    assert_eq!(union, Rect::new(0.0, -10.0, 60.0, 30.0));
    assert!(rect.contains([10.0, 20.0]), "top-left corner is inclusive");
    assert!(
        rect.contains([110.0, 70.0]),
        "bottom-right corner is inclusive"
    );
    assert!(rect.contains([60.0, 45.0]));
    assert!(!rect.contains([9.99, 20.0]));
    assert!(!rect.contains([110.01, 70.0]));
}

#[test]
fn rect_overlap_area_respects_margin() {
    let a = Rect::new(0.0, 0.0, 100.0, 50.0);
    let b = Rect::new(90.0, 40.0, 100.0, 50.0);
    assert_close(a.overlap_area(&b, 0.0), 100.0, 1.0e-4, "raw overlap 10×10");
    assert_close(
        a.overlap_area(&b, 6.0),
        484.0,
        1.0e-4,
        "margin 6 grows overlap on both axes: 22×22",
    );
    let far = Rect::new(200.0, 0.0, 10.0, 10.0);
    assert_eq!(a.overlap_area(&far, 0.0), 0.0);
    assert_eq!(a.overlap_area(&far, 6.0), 0.0);
    let small = Rect::new(0.0, 0.0, 10.0, 10.0);
    let gap = Rect::new(20.0, 0.0, 10.0, 10.0);
    assert_eq!(
        small.overlap_area(&gap, 5.0),
        0.0,
        "gap equal to margin is free"
    );
    assert!(
        small.overlap_area(&gap, 6.0) > 0.0,
        "margin larger than the gap overlaps"
    );
}

#[test]
fn rect_from_points_bounds_a_set_or_returns_none() {
    assert_eq!(Rect::from_points(Vec::<[f32; 2]>::new()), None);
    let bounds = Rect::from_points([[1.0, 2.0], [5.0, -1.0], [-3.0, 4.0]]);
    assert_eq!(bounds, Some(Rect::new(-3.0, -1.0, 8.0, 5.0)));
    assert_eq!(
        Rect::from_points([[7.0, 8.0]]),
        Some(Rect::new(7.0, 8.0, 0.0, 0.0))
    );
}

#[test]
fn clamp_bend_limits_and_falls_back_for_non_finite() {
    assert_eq!(clamp_bend(-1.0), MIN_BEND);
    assert_eq!(clamp_bend(1.0), MAX_BEND);
    assert_eq!(clamp_bend(0.3), 0.3);
    assert_eq!(clamp_bend(f32::NAN), DEFAULT_BEND);
    assert_eq!(clamp_bend(f32::INFINITY), DEFAULT_BEND);
    assert_eq!(clamp_bend(f32::NEG_INFINITY), DEFAULT_BEND);
}

#[test]
fn cubic_curve_matches_cubic_geo_formula() {
    let a = [0.0, 0.0];
    let b = [200.0, 100.0];
    let curve = cubic_curve(a, b, 0.2);
    assert_eq!(curve.start, a);
    assert_eq!(curve.end, b);
    // d = (200, 100), dist/2 ≈ 111.8 < 210, n*k = (-dy, dx) * bend / 2 = (-10, 20).
    assert_point_close(curve.c1, [46.0, 48.0], EPS, "c1 = a + 0.28*d + n*k");
    assert_point_close(curve.c2, [134.0, 92.0], EPS, "c2 = b - 0.28*d + n*k");
    assert_point_close(curve.point_at(0.0), a, EPS, "point_at(0) = start");
    assert_point_close(curve.point_at(1.0), b, EPS, "point_at(1) = end");
    assert_point_close(curve.point_at(-1.0), a, EPS, "t below 0 clamps to start");
    assert_point_close(curve.point_at(2.0), b, EPS, "t above 1 clamps to end");
    assert_point_close(
        curve.point_at(0.5),
        [92.5, 65.0],
        EPS,
        "midpoint of the cubic Bezier",
    );
    assert_point_close(
        curve.point_at(f32::NAN),
        [92.5, 65.0],
        EPS,
        "NaN t falls back to 0.5",
    );
    assert_point_close(
        curve.tangent_at(0.0),
        [138.0, 144.0],
        1.0e-2,
        "tangent at start = 3*(c1-start)",
    );
    assert_point_close(
        curve.tangent_at(1.0),
        [198.0, 24.0],
        1.0e-2,
        "tangent at end = 3*(end-c2)",
    );
}

#[test]
fn cubic_curve_caps_bend_and_handles_straight_and_non_finite_bend() {
    let long = cubic_curve([0.0, 0.0], [1000.0, 0.0], 0.16);
    // dist/2 = 500 > ROAD_BEND_SCALE = 210 → k = 0.16 * 210 = 33.6.
    assert_point_close(long.c1, [280.0, 33.6], 1.0e-3, "c1 bend is capped");
    assert_point_close(long.c2, [720.0, 33.6], 1.0e-3, "c2 bend is capped");

    let nan_bend = cubic_curve([10.0, 20.0], [210.0, 80.0], f32::NAN);
    assert_eq!(
        nan_bend,
        cubic_curve([10.0, 20.0], [210.0, 80.0], DEFAULT_BEND)
    );

    let straight = cubic_curve([0.0, 0.0], [100.0, 0.0], 0.0);
    assert_point_close(straight.c1, [28.0, 0.0], EPS, "straight c1");
    assert_point_close(straight.c2, [72.0, 0.0], EPS, "straight c2");
    assert_eq!(straight.end_tangent_dir(), [1.0, 0.0]);
    assert_eq!(straight.tangent_at(0.5), [108.0, 0.0]);
}

#[test]
fn curved_arrow_puts_tip_fourteen_pixels_before_target() {
    let a = [0.0, 0.0];
    let b = [200.0, 0.0];
    let straight = curved_arrow(a, b, 0.0);
    assert_point_close(
        straight.tip,
        [186.0, 0.0],
        EPS,
        "straight tip = b - ARROW_GAP along x",
    );
    assert_eq!(straight.target, b);
    assert_eq!(straight.dir, [1.0, 0.0]);
    assert_close(
        dist(straight.tip, b),
        ARROW_GAP,
        EPS,
        "tip stays ARROW_GAP away from target",
    );
    assert_eq!(straight.curve.end, straight.tip);

    let curved = curved_arrow([10.0, 20.0], [250.0, 140.0], 0.3);
    let full = cubic_curve([10.0, 20.0], [250.0, 140.0], 0.3);
    let end_dir = full.end_tangent_dir();
    let expected_tip = [
        250.0 - end_dir[0] * ARROW_GAP,
        140.0 - end_dir[1] * ARROW_GAP,
    ];
    assert_point_close(
        curved.tip,
        expected_tip,
        EPS,
        "tip comes from the full curve end tangent",
    );
    assert_close(
        dist(curved.tip, [250.0, 140.0]),
        ARROW_GAP,
        EPS,
        "curved tip distance",
    );
    assert_eq!(curved.curve, cubic_curve([10.0, 20.0], expected_tip, 0.3));
    assert_eq!(curved.dir, curved.curve.end_tangent_dir());
    assert_eq!(curved.target, [250.0, 140.0]);
}

#[test]
fn arrow_points_follow_tip_left_notch_right_order() {
    let tip = [100.0, 50.0];
    let dir = [1.0, 0.0];
    let core = arrow_core(tip, dir);
    assert_eq!(core[0], tip);
    assert_point_close(
        core[1],
        [88.8, 55.1],
        EPS,
        "left wing = base + perp * half_width",
    );
    assert_point_close(
        core[2],
        [92.16, 50.0],
        EPS,
        "notch = tip - dir * len * notch",
    );
    assert_point_close(
        core[3],
        [88.8, 44.9],
        EPS,
        "right wing = base - perp * half_width",
    );
    let casing = arrow_casing(tip, dir);
    assert_eq!(casing[0], tip);
    assert_point_close(casing[1], [84.5, 57.4], EPS, "casing left wing");
    assert_point_close(casing[2], [88.84, 50.0], EPS, "casing notch");
    assert_point_close(casing[3], [84.5, 42.6], EPS, "casing right wing");

    let explicit = arrow_points(tip, [0.0, 2.0], 10.0, 4.0, 0.5);
    assert_eq!(explicit[0], tip);
    assert_point_close(
        explicit[1],
        [96.0, 40.0],
        EPS,
        "normalized dir [0,1] → perp [-1,0]",
    );
    assert_point_close(explicit[2], [100.0, 45.0], EPS, "explicit notch");
    assert_point_close(explicit[3], [104.0, 40.0], EPS, "explicit right wing");

    let zero_dir = arrow_points([10.0, 20.0], [0.0, 0.0], 10.0, 4.0, 0.5);
    assert_eq!(zero_dir[0], [10.0, 20.0]);
    assert_point_close(
        zero_dir[1],
        [0.0, 24.0],
        EPS,
        "zero dir falls back to [1,0]",
    );
    assert_point_close(zero_dir[2], [5.0, 20.0], EPS, "zero dir notch");
    assert_point_close(zero_dir[3], [0.0, 16.0], EPS, "zero dir right wing");
}

#[test]
fn anchor_world_pos_uses_normalized_image_coordinates() {
    let loc = location(
        "loc-a",
        100.0,
        50.0,
        400.0,
        2.0,
        vec![
            anchor("pin-a", 0.25, 0.5),
            anchor("pin-b", 0.0, 0.0),
            anchor("pin-c", 1.0, 1.0),
        ],
    );
    let pins = &loc.anchors;
    assert_point_close(
        anchor_world_pos(&loc, &pins[0]),
        [200.0, 150.0],
        EPS,
        "x + u*width, y + v*(width/aspect)",
    );
    assert_point_close(
        anchor_world_pos(&loc, &pins[1]),
        [100.0, 50.0],
        EPS,
        "u=v=0 is the image top-left corner",
    );
    assert_point_close(
        anchor_world_pos(&loc, &pins[2]),
        [500.0, 250.0],
        EPS,
        "u=v=1 is the image bottom-right corner",
    );
    assert_eq!(
        location_image_rect(&loc),
        Rect::new(100.0, 50.0, 400.0, 200.0)
    );
    assert_eq!(
        location_frame_rect(&loc),
        Rect::new(93.0, 43.0, 414.0, 214.0)
    );
    assert_eq!(
        location_card_rect(&loc),
        Rect::new(
            93.0,
            43.0,
            414.0,
            200.0 + FRAME_PAD + LOCATION_PLAQUE_HEIGHT
        )
    );
    assert_eq!(resize_handle_center(&loc), [500.0, 250.0]);
}

#[test]
fn move_and_resize_keep_normalized_anchor_and_move_world_point() {
    let mut loc = location(
        "loc-a",
        100.0,
        50.0,
        400.0,
        2.0,
        vec![anchor("pin-a", 0.25, 0.5)],
    );
    let before = anchor_world_pos(&loc, &loc.anchors[0]);
    assert_point_close(before, [200.0, 150.0], EPS, "initial world position");

    loc.x += 30.0;
    loc.y -= 20.0;
    let moved = anchor_world_pos(&loc, &loc.anchors[0]);
    assert_point_close(moved, [230.0, 130.0], EPS, "move shifts the world point");
    assert_eq!(
        (loc.anchors[0].u, loc.anchors[0].v),
        (0.25, 0.5),
        "move does not change u,v"
    );

    loc.width = 600.0;
    let resized = anchor_world_pos(&loc, &loc.anchors[0]);
    // height = 600 / 2 = 300; x = 130 + 0.25*600 = 280; y = 30 + 0.5*300 = 180.
    assert_point_close(
        resized,
        [280.0, 180.0],
        EPS,
        "resize recomputes the world point from the same u,v",
    );
    assert_ne!(resized, moved, "resize changes the world point");
    assert_eq!(
        (loc.anchors[0].u, loc.anchors[0].v),
        (0.25, 0.5),
        "resize does not change u,v"
    );
    let relative = [
        (resized[0] - loc.x) / loc.width,
        (resized[1] - loc.y) / (loc.width / loc.aspect),
    ];
    assert_point_close(
        relative,
        [0.25, 0.5],
        1.0e-5,
        "normalized coordinates survive move and resize",
    );
}

#[test]
fn find_anchor_and_world_pos_by_id_locate_anchor() {
    let atlas = project(
        vec![
            location(
                "loc-a",
                0.0,
                0.0,
                100.0,
                1.0,
                vec![anchor("pin-a", 0.2, 0.4)],
            ),
            location(
                "loc-b",
                300.0,
                100.0,
                200.0,
                2.0,
                vec![anchor("pin-b", 0.5, 0.5)],
            ),
        ],
        Vec::new(),
        Vec::new(),
    );
    let pin_b = AnchorId::from("pin-b");
    let (found_location, found_anchor) = find_anchor(&atlas, &pin_b).expect("pin-b must exist");
    assert_eq!(found_location.id, LocationId::from("loc-b"));
    assert_eq!(found_anchor.id, pin_b);
    let pos = anchor_world_pos_by_id(&atlas, &pin_b).expect("pin-b world position");
    // loc-b: height = 200 / 2 = 100; center anchor → [300 + 100, 100 + 50].
    assert_point_close(pos, [400.0, 150.0], EPS, "world position by id");
    let missing = AnchorId::from("pin-missing");
    assert!(find_anchor(&atlas, &missing).is_none());
    assert!(anchor_world_pos_by_id(&atlas, &missing).is_none());
}

#[test]
fn note_rect_and_height_estimate_grow_with_text_lines() {
    let short = note("note-a", 10.0, 20.0, "коротко", 0);
    assert_eq!(note_height(&short), NOTE_BASE_HEIGHT + NOTE_MIN_TEXT_HEIGHT);
    assert_eq!(
        note_rect(&short),
        Rect::new(
            10.0,
            20.0,
            NOTE_WIDTH,
            NOTE_BASE_HEIGHT + NOTE_MIN_TEXT_HEIGHT
        )
    );
    let long_text = "а".repeat(NOTE_TEXT_CHARS_PER_LINE * 2 + 1);
    let long = note("note-b", 0.0, 0.0, &long_text, 0);
    let expected_height = NOTE_BASE_HEIGHT
        + (3.0 * NOTE_TEXT_LINE_HEIGHT + NOTE_TEXT_LINE_PADDING).max(NOTE_MIN_TEXT_HEIGHT);
    assert_close(
        note_height(&long),
        expected_height,
        1.0e-3,
        "height grows with the estimated line count",
    );
    assert!(note_height(&long) > note_height(&short));
}

// ---------------------------------------------------------------------------
// Waypoints и формы путей (Over)
// ---------------------------------------------------------------------------

#[test]
fn default_flex_waypoints_are_one_third_two_thirds_with_opposite_bend() {
    let defaults = default_flex_waypoints();
    assert_eq!(defaults.len(), 2);
    assert_close(defaults[0].along, 1.0 / 3.0, 1.0e-6, "first along = 1/3");
    assert_close(defaults[0].across, 0.12, 1.0e-6, "first across = +0.12");
    assert_close(defaults[1].along, 2.0 / 3.0, 1.0e-6, "second along = 2/3");
    assert_close(defaults[1].across, -0.12, 1.0e-6, "second across = -0.12");
    assert_eq!(DEFAULT_FLEX_ALONG, [1.0 / 3.0, 2.0 / 3.0]);
    assert_eq!(DEFAULT_FLEX_ACROSS, 0.12);
    assert_eq!(defaults, DEFAULT_FLEX_WAYPOINTS.to_vec());
}

#[test]
fn default_angular_waypoints_build_z_or_l_knee_and_skip_axis_chords() {
    let a = [0.0, 0.0];
    let b = [100.0, 100.0];
    let wide = default_angular_waypoints(a, b);
    assert_eq!(wide.len(), 2);
    // |dx| >= |dy| → колено по mid.x: [50, 0] и [50, 100].
    assert_point_close(
        wide[0].to_world(a, b),
        [50.0, 0.0],
        EPS,
        "first knee of the Z-shaped default",
    );
    assert_point_close(
        wide[1].to_world(a, b),
        [50.0, 100.0],
        EPS,
        "second knee of the Z-shaped default",
    );

    let c = [0.0, 0.0];
    let d = [40.0, 200.0];
    let tall = default_angular_waypoints(c, d);
    assert_eq!(tall.len(), 2);
    // |dy| > |dx| → колено по mid.y: [0, 100] и [40, 100].
    assert_point_close(
        tall[0].to_world(c, d),
        [0.0, 100.0],
        EPS,
        "first knee of the L-shaped default",
    );
    assert_point_close(
        tall[1].to_world(c, d),
        [40.0, 100.0],
        EPS,
        "second knee of the L-shaped default",
    );

    assert!(
        default_angular_waypoints([0.0, 0.0], [100.0, 0.0]).is_empty(),
        "horizontal chord needs no extra knee"
    );
    assert!(
        default_angular_waypoints([0.0, 0.0], [0.0, 100.0]).is_empty(),
        "vertical chord needs no extra knee"
    );
    assert!(
        default_angular_waypoints([5.0, 5.0], [5.0, 5.0]).is_empty(),
        "degenerate chord needs no extra knee"
    );
    assert!(
        default_angular_waypoints([0.0, 0.0], [f32::NAN, 50.0]).is_empty(),
        "non-finite chord needs no extra knee"
    );
    assert!(default_waypoints(a, b, PathShape::Curved).is_empty());
    assert_eq!(
        default_waypoints(a, b, PathShape::Flex),
        default_flex_waypoints()
    );
    assert_eq!(default_waypoints(a, b, PathShape::Angular), wide);
}

#[test]
fn resolved_waypoints_use_defaults_without_mutating_and_cap_at_max_waypoints() {
    let a = [0.0, 0.0];
    let b = [300.0, 0.0];
    let stored: Vec<PathWaypoint> = Vec::new();
    let flex = resolved_waypoints(a, b, PathShape::Flex, &stored);
    assert_eq!(flex, default_flex_waypoints());
    assert!(
        stored.is_empty(),
        "defaults are not written into stored waypoints"
    );
    let flex_positions = resolved_waypoint_positions(a, b, PathShape::Flex, &stored);
    assert_eq!(flex_positions.len(), 2);
    assert_point_close(
        flex_positions[0],
        [100.0, 36.0],
        EPS,
        "first default Flex position",
    );
    assert_point_close(
        flex_positions[1],
        [200.0, -36.0],
        EPS,
        "second default Flex position",
    );

    let stored_custom = [PathWaypoint {
        along: 0.2,
        across: 0.1,
    }];
    assert_eq!(
        resolved_waypoints(a, b, PathShape::Curved, &stored_custom),
        Vec::<PathWaypoint>::new(),
        "Curved ignores stored waypoints"
    );
    assert_eq!(
        resolved_waypoints(a, b, PathShape::Flex, &stored_custom),
        stored_custom.to_vec()
    );

    let many: Vec<PathWaypoint> = (0..MAX_WAYPOINTS + 3)
        .map(|index| PathWaypoint {
            along: index as f32 / 12.0,
            across: 0.05,
        })
        .collect();
    let capped = resolved_waypoints(a, b, PathShape::Angular, &many);
    assert_eq!(capped.len(), MAX_WAYPOINTS);
    assert_eq!(capped, many[..MAX_WAYPOINTS].to_vec());
    let positions = resolved_waypoint_positions(a, b, PathShape::Angular, &many);
    assert_eq!(positions.len(), MAX_WAYPOINTS);
    assert_point_close(
        positions[0],
        many[0].to_world(a, b),
        EPS,
        "positions map stored waypoints through to_world",
    );
    assert_eq!(MAX_WAYPOINTS, 8);
}

#[test]
fn curved_over_geometry_matches_cubic_arrow() {
    let a = [10.0, 20.0];
    let b = [250.0, 140.0];
    let geometry = build_path_geometry(a, b, PathShape::Curved, PathRouting::Over, 0.3, &[], &[]);
    let arrow = curved_arrow(a, b, 0.3);
    assert_eq!(geometry.start, a);
    assert_eq!(geometry.target, b);
    assert_eq!(geometry.shape, PathShape::Curved);
    assert_eq!(geometry.routing, PathRouting::Over);
    assert_eq!(geometry.tip, arrow.tip);
    assert_eq!(geometry.dir, arrow.dir);
    assert_eq!(
        geometry.segments,
        vec![PathSegment::Cubic {
            c1: arrow.curve.c1,
            c2: arrow.curve.c2,
            to: arrow.tip,
        }]
    );
    assert_eq!(geometry.end(), arrow.tip);
    assert_close(
        dist(geometry.tip, b),
        ARROW_GAP,
        EPS,
        "tip is ARROW_GAP before B",
    );
}

#[test]
fn flex_over_geometry_passes_through_stored_and_default_waypoints() {
    let a = [0.0, 0.0];
    let b = [300.0, 0.0];
    let geometry = build_path_geometry(a, b, PathShape::Flex, PathRouting::Over, 0.0, &[], &[]);
    assert_eq!(
        geometry.segments.len(),
        3,
        "two default waypoints split the curve into three cubics"
    );
    assert!(
        geometry
            .segments
            .iter()
            .all(|segment| matches!(segment, PathSegment::Cubic { .. }))
    );
    assert_eq!(geometry.tip, geometry.end());
    let flattened = geometry.flatten(0.1);
    for expected in [[100.0, 36.0], [200.0, -36.0]] {
        assert!(
            flattened.iter().any(|point| dist(*point, expected) <= 0.05),
            "default waypoint {expected:?} must lie on the curve"
        );
    }

    let stored = [
        PathWaypoint {
            along: 0.25,
            across: 0.1,
        },
        PathWaypoint {
            along: 0.5,
            across: -0.2,
        },
        PathWaypoint {
            along: 0.8,
            across: 0.05,
        },
    ];
    let custom = build_path_geometry(a, b, PathShape::Flex, PathRouting::Over, 0.0, &stored, &[]);
    assert_eq!(custom.segments.len(), 4);
    let custom_flat = custom.flatten(0.1);
    for waypoint in stored {
        let expected = waypoint.to_world(a, b);
        assert!(
            custom_flat
                .iter()
                .any(|point| dist(*point, expected) <= 0.05),
            "stored waypoint {expected:?} must be a knot of the curve"
        );
    }
    assert_close(
        dist(custom.tip, b),
        ARROW_GAP,
        EPS,
        "flex tip stays ARROW_GAP before target",
    );
    assert_eq!(geometry.routing, PathRouting::Over);
}

#[test]
fn angular_over_geometry_is_a_polyline_through_waypoints_with_miter_vertices() {
    let a = [0.0, 0.0];
    let b = [300.0, 0.0];
    let stored = [
        PathWaypoint {
            along: 0.25,
            across: 0.1,
        },
        PathWaypoint {
            along: 0.75,
            across: 0.0,
        },
    ];
    let geometry = build_path_geometry(
        a,
        b,
        PathShape::Angular,
        PathRouting::Over,
        0.0,
        &stored,
        &[],
    );
    assert_eq!(geometry.segments.len(), 3);
    assert!(
        geometry
            .segments
            .iter()
            .all(|segment| matches!(segment, PathSegment::Line { .. }))
    );
    let vertices = geometry.flatten(0.5);
    assert_eq!(vertices.len(), 4);
    assert_point_close(vertices[0], a, EPS, "polyline starts at A");
    assert_point_close(
        vertices[1],
        [75.0, 30.0],
        EPS,
        "first stored waypoint is a vertex",
    );
    assert_point_close(
        vertices[2],
        [225.0, 0.0],
        EPS,
        "second stored waypoint is a vertex",
    );
    assert_point_close(
        vertices[3],
        [286.0, 0.0],
        EPS,
        "tip is a vertex ARROW_GAP before B",
    );
    assert_eq!(geometry.tip, [286.0, 0.0]);
    assert_eq!(geometry.dir, [1.0, 0.0]);
    assert_eq!(geometry.target, b);

    let defaults = build_path_geometry(
        a,
        [100.0, 100.0],
        PathShape::Angular,
        PathRouting::Over,
        0.0,
        &[],
        &[],
    );
    let default_vertices = defaults.flatten(0.5);
    assert_eq!(default_vertices.len(), 4);
    assert_point_close(default_vertices[1], [50.0, 0.0], EPS, "default knee 1");
    assert_point_close(default_vertices[2], [50.0, 100.0], EPS, "default knee 2");
    assert_point_close(default_vertices[3], [86.0, 100.0], EPS, "default tip");

    let straight = build_path_geometry(
        a,
        [100.0, 0.0],
        PathShape::Angular,
        PathRouting::Over,
        0.0,
        &[],
        &[],
    );
    assert_eq!(
        straight.segments,
        vec![PathSegment::Line { to: [86.0, 0.0] }]
    );
    assert_eq!(straight.flatten(0.5), vec![a, [86.0, 0.0]]);
}

#[test]
fn straight_geometry_arc_length_point_tangent_and_sampling() {
    let geometry = build_path_geometry(
        [0.0, 0.0],
        [100.0, 0.0],
        PathShape::Angular,
        PathRouting::Over,
        0.0,
        &[],
        &[],
    );
    assert_eq!(geometry.tip, [86.0, 0.0]);
    assert_close(
        geometry.length(),
        86.0,
        1.0e-3,
        "length of the straight line to tip",
    );
    assert_eq!(geometry.midpoint(), [43.0, 0.0]);
    assert_eq!(geometry.point_at(0.0), [0.0, 0.0]);
    assert_eq!(geometry.point_at(0.25), [21.5, 0.0]);
    assert_eq!(geometry.point_at(0.5), [43.0, 0.0]);
    assert_eq!(geometry.point_at(1.0), [86.0, 0.0]);
    assert_eq!(geometry.point_at(-1.0), [0.0, 0.0]);
    assert_eq!(geometry.point_at(2.0), [86.0, 0.0]);
    assert_eq!(geometry.point_at(f32::NAN), [43.0, 0.0]);
    assert_eq!(geometry.tangent_at(0.0), [1.0, 0.0]);
    assert_eq!(geometry.tangent_at(0.5), [1.0, 0.0]);
    assert_eq!(geometry.tangent_at(1.0), [1.0, 0.0]);

    let samples = geometry.sample(10.0);
    assert_eq!(samples.len(), 10, "ceil(86 / 10) + 1 samples");
    assert_point_close(samples[0], [0.0, 0.0], EPS, "sampling starts at A");
    assert_point_close(
        samples[samples.len() - 1],
        [86.0, 0.0],
        EPS,
        "sampling ends at the tip",
    );
    for pair in samples.windows(2) {
        let step = dist(pair[0], pair[1]);
        assert!(
            step <= 10.0 + EPS,
            "sample spacing {step} must not exceed the requested step"
        );
        assert!(pair[1][0] > pair[0][0], "samples progress toward the tip");
    }
    let coarse = geometry.sample(1000.0);
    assert_eq!(coarse.len(), 2);
    assert_eq!(geometry.flatten(0.25), vec![[0.0, 0.0], [86.0, 0.0]]);
}

#[test]
fn curved_geometry_length_midpoint_and_samples_lie_on_curve() {
    let a = [0.0, 0.0];
    let b = [200.0, 100.0];
    let geometry = build_path_geometry(a, b, PathShape::Curved, PathRouting::Over, 0.2, &[], &[]);
    let arrow = curved_arrow(a, b, 0.2);
    let flat_length: f32 = geometry
        .flatten(0.05)
        .windows(2)
        .map(|pair| dist(pair[0], pair[1]))
        .sum();
    assert_close(
        geometry.length(),
        flat_length,
        1.0e-2,
        "length equals the flattened arc length",
    );
    assert!(
        geometry.length() > dist(a, arrow.tip),
        "curved arc is longer than the straight chord"
    );
    let mid = geometry.midpoint();
    assert!(geometry.hit(mid, 1.0), "midpoint lies on the curve");
    assert_eq!(mid, geometry.point_at(0.5));

    let samples = geometry.sample(2.0);
    assert!(
        samples.len() > 20,
        "2 px sampling produces a dense polyline"
    );
    assert_point_close(samples[0], a, EPS, "samples start at A");
    assert_point_close(
        *samples.last().expect("samples are not empty"),
        geometry.tip,
        EPS,
        "samples end at the tip",
    );
    for pair in samples.windows(2) {
        assert!(
            dist(pair[0], pair[1]) <= 2.0 + EPS,
            "sample spacing must not exceed 2 px"
        );
    }
    let flat = geometry.flatten(0.25);
    assert_point_close(flat[0], a, EPS, "flatten starts at A");
    assert_point_close(
        *flat.last().expect("flatten is not empty"),
        geometry.tip,
        EPS,
        "flatten ends at the tip",
    );
    assert!(flat.len() > 2, "the cubic is flattened into a polyline");
    let tangent = geometry.tangent_at(0.5);
    assert_close(
        tangent[0].hypot(tangent[1]),
        1.0,
        1.0e-3,
        "tangent is a unit vector",
    );
    assert_eq!(geometry.arrow_core()[0], geometry.tip);
    assert_eq!(geometry.arrow_casing()[0], geometry.tip);
}

#[test]
fn geometry_distance_and_hit_respect_tolerance() {
    let geometry = build_path_geometry(
        [0.0, 0.0],
        [100.0, 0.0],
        PathShape::Angular,
        PathRouting::Over,
        0.0,
        &[],
        &[],
    );
    assert_close(
        geometry.distance_to_point([43.0, 5.0]),
        5.0,
        EPS,
        "perpendicular distance to the segment",
    );
    assert!(
        geometry.hit([43.0, 8.0], PATH_HIT_TOLERANCE),
        "8 px is inside tolerance"
    );
    assert!(
        geometry.hit([43.0, 9.5], PATH_HIT_TOLERANCE),
        "9.5 px is inside tolerance"
    );
    assert!(
        !geometry.hit([43.0, 10.5], PATH_HIT_TOLERANCE),
        "10.5 px is outside tolerance"
    );
    assert_close(
        geometry.distance_to_point([-10.0, 0.0]),
        10.0,
        EPS,
        "distance to the start endpoint",
    );
    assert_close(
        geometry.distance_to_point([96.0, 0.0]),
        10.0,
        EPS,
        "distance to the tip endpoint",
    );
    assert_eq!(geometry.distance_to_point([43.0, 0.0]), 0.0);
}

// ---------------------------------------------------------------------------
// Around
// ---------------------------------------------------------------------------

#[test]
fn around_curves_around_single_obstacle_for_every_shape() {
    let a = [0.0, 0.0];
    let b = [400.0, 0.0];
    let frame = Rect::new(160.0, -60.0, 80.0, 120.0);
    let obstacles = [frame];
    let expanded = [frame.inflate(ROUTE_CLEARANCE)];
    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        let geometry = build_path_geometry(a, b, shape, PathRouting::Around, 0.4, &[], &obstacles);
        assert_eq!(
            geometry.routing,
            PathRouting::Around,
            "{shape:?} must route around an obstacle on the chord"
        );
        assert_eq!(geometry.shape, shape);
        assert_samples_outside(&geometry, &expanded);
        assert_close(
            dist(geometry.tip, b),
            ARROW_GAP,
            EPS,
            "tip stays ARROW_GAP before B",
        );
        assert_eq!(geometry.end(), geometry.tip);
        let deviation = geometry
            .flatten(0.25)
            .iter()
            .map(|point| (point[1] - a[1]).abs())
            .reduce(f32::max)
            .unwrap_or(0.0);
        assert!(
            deviation > 60.0,
            "{shape:?} must leave the straight chord to clear the obstacle"
        );
        match shape {
            PathShape::Angular => assert!(
                geometry
                    .segments
                    .iter()
                    .all(|segment| matches!(segment, PathSegment::Line { .. }))
            ),
            PathShape::Curved | PathShape::Flex => assert!(
                geometry
                    .segments
                    .iter()
                    .any(|segment| matches!(segment, PathSegment::Cubic { .. }))
            ),
        }
    }
}

#[test]
fn around_handles_multiple_obstacles_independent_of_order() {
    let a = [0.0, 0.0];
    let b = [640.0, 0.0];
    let first = Rect::new(100.0, -50.0, 80.0, 110.0);
    let second = Rect::new(300.0, -20.0, 80.0, 110.0);
    let third = Rect::new(500.0, -80.0, 80.0, 130.0);
    let expanded = [
        first.inflate(ROUTE_CLEARANCE),
        second.inflate(ROUTE_CLEARANCE),
        third.inflate(ROUTE_CLEARANCE),
    ];
    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        let ordered = build_path_geometry(
            a,
            b,
            shape,
            PathRouting::Around,
            0.3,
            &[],
            &[first, second, third],
        );
        let reversed = build_path_geometry(
            a,
            b,
            shape,
            PathRouting::Around,
            0.3,
            &[],
            &[third, second, first],
        );
        let shuffled = build_path_geometry(
            a,
            b,
            shape,
            PathRouting::Around,
            0.3,
            &[],
            &[second, third, first],
        );
        let repeated = build_path_geometry(
            a,
            b,
            shape,
            PathRouting::Around,
            0.3,
            &[],
            &[first, second, third],
        );
        assert_eq!(ordered.routing, PathRouting::Around);
        assert_eq!(
            ordered, reversed,
            "obstacle order must not change the route ({shape:?})"
        );
        assert_eq!(
            ordered, shuffled,
            "obstacle order must not change the route ({shape:?})"
        );
        assert_eq!(ordered, repeated, "route must be deterministic ({shape:?})");
        assert_samples_outside(&ordered, &expanded);
        assert_close(
            dist(ordered.tip, b),
            ARROW_GAP,
            EPS,
            "tip stays ARROW_GAP before B",
        );
    }
}

#[test]
fn around_ignores_bend_and_waypoints_but_fallback_uses_them() {
    let a = [0.0, 0.0];
    let b = [400.0, 0.0];
    let obstacle = [Rect::new(160.0, -60.0, 80.0, 120.0)];
    let waypoints = [
        PathWaypoint {
            along: 0.5,
            across: 1.5,
        },
        PathWaypoint {
            along: 0.2,
            across: -1.0,
        },
    ];
    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        let plain = build_path_geometry(a, b, shape, PathRouting::Around, 0.0, &[], &obstacle);
        let with_extras = build_path_geometry(
            a,
            b,
            shape,
            PathRouting::Around,
            0.55,
            &waypoints,
            &obstacle,
        );
        assert_eq!(plain.routing, PathRouting::Around);
        assert_eq!(with_extras.routing, PathRouting::Around);
        assert_eq!(
            plain, with_extras,
            "Around must ignore bend and waypoints ({shape:?})"
        );

        let fallback_plain = build_path_geometry(a, b, shape, PathRouting::Around, 0.0, &[], &[]);
        let fallback_extras =
            build_path_geometry(a, b, shape, PathRouting::Around, 0.55, &waypoints, &[]);
        assert_eq!(fallback_plain.routing, PathRouting::Over);
        assert_eq!(fallback_extras.routing, PathRouting::Over);
        assert_ne!(
            fallback_plain, fallback_extras,
            "Over fallback uses bend/waypoints ({shape:?})"
        );
    }
}

#[test]
fn around_falls_back_to_over_when_anchor_is_inside_clearance() {
    let a = [0.0, 0.0];
    let b = [400.0, 0.0];
    let blocker = [Rect::new(-20.0, -20.0, 40.0, 40.0)];
    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        let around = build_path_geometry(a, b, shape, PathRouting::Around, 0.2, &[], &blocker);
        let over = build_path_geometry(a, b, shape, PathRouting::Over, 0.2, &[], &blocker);
        assert_eq!(
            around.routing,
            PathRouting::Over,
            "blocked anchor falls back to Over ({shape:?})"
        );
        assert_eq!(
            around, over,
            "fallback equals the Over geometry of the same shape ({shape:?})"
        );
    }
}

#[test]
fn around_without_obstacles_equals_over_geometry() {
    let a = [10.0, 20.0];
    let b = [310.0, 140.0];
    let waypoints = [PathWaypoint {
        along: 0.4,
        across: 0.15,
    }];
    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        let around = build_path_geometry(a, b, shape, PathRouting::Around, 0.25, &waypoints, &[]);
        let over = build_path_geometry(a, b, shape, PathRouting::Over, 0.25, &waypoints, &[]);
        assert_eq!(around.routing, PathRouting::Over);
        assert_eq!(
            around, over,
            "no obstacles → deterministic Over geometry ({shape:?})"
        );
    }
}

#[test]
fn around_short_chord_keeps_euclidean_tip_gap_of_fourteen_pixels() {
    // F-01: |AB| = 12 < ARROW_GAP = 14, но чужое препятствие включает режим Around.
    let a = [0.0, 0.0];
    let b = [12.0, 0.0];
    let obstacle = [Rect::new(100.0, 100.0, 50.0, 50.0)];
    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        let around = build_path_geometry(
            a,
            b,
            shape,
            PathRouting::Around,
            DEFAULT_BEND,
            &[],
            &obstacle,
        );
        assert_close(
            dist(around.tip, b),
            ARROW_GAP,
            EPS,
            "tip stays exactly ARROW_GAP (Euclidean) from target when |AB| < ARROW_GAP",
        );
        assert_eq!(around.end(), around.tip, "{shape:?} geometry ends at tip");
        assert_eq!(around.target, b);
        assert_eq!(around.shape, shape);
        if around.routing == PathRouting::Over {
            let over = build_path_geometry(a, b, shape, PathRouting::Over, DEFAULT_BEND, &[], &[]);
            assert_eq!(
                around, over,
                "short-chord fallback must equal the Over geometry ({shape:?})"
            );
        } else {
            assert_eq!(around.routing, PathRouting::Around);
        }
    }
}

#[test]
fn path_geometry_returns_none_when_anchor_is_missing() {
    let atlas = project(
        vec![location(
            "loc-a",
            0.0,
            0.0,
            100.0,
            1.0,
            vec![anchor("pin-a", 0.5, 0.5)],
        )],
        Vec::new(),
        Vec::new(),
    );
    let missing_to = shaped_path(
        "way-x",
        "pin-a",
        "pin-missing",
        PathShape::Curved,
        PathRouting::Around,
    );
    assert!(path_geometry(&atlas, &missing_to).is_none());
    let missing_from = shaped_path(
        "way-y",
        "pin-missing",
        "pin-a",
        PathShape::Curved,
        PathRouting::Over,
    );
    assert!(path_geometry(&atlas, &missing_from).is_none());
    let valid = path("way-z", "pin-a", "pin-a");
    assert!(path_geometry(&atlas, &valid).is_some());
}

// ---------------------------------------------------------------------------
// Подписи
// ---------------------------------------------------------------------------

#[test]
fn label_size_estimates_match_mock_heuristics() {
    assert_eq!(LABEL_HEIGHT, 28.0);
    assert_eq!(LABEL_MARGIN, 6.0);
    // "Соляной тракт" = 13 символов → 84 + 14 = 98; "3 дня" = 5 → 32 + 14 = 46; + 46.
    assert_eq!(estimate_label_width("Соляной тракт", "3 дня"), 190.0);
    assert_eq!(
        estimate_label_size("Соляной тракт", "3 дня"),
        [190.0, LABEL_HEIGHT]
    );
    // Пустые тексты используют плейсхолдеры: "Название пути…" (14) → 104, "время" (5) → 46.
    assert_eq!(estimate_label_width("", ""), 196.0);
    // Короткие тексты упираются в минимумы 48 и 38.
    assert_eq!(estimate_label_width("A", "1"), 132.0);
    let long_name = "Н".repeat(100);
    let long_duration = "ч".repeat(100);
    assert_eq!(
        estimate_label_width(&long_name, &long_duration),
        446.0,
        "long texts clamp to 250 + 150 + 46"
    );
}

#[test]
fn choose_label_pos_uses_midpoint_when_free() {
    let geometry = build_path_geometry(
        [0.0, 0.0],
        [100.0, 0.0],
        PathShape::Angular,
        PathRouting::Over,
        0.0,
        &[],
        &[],
    );
    let placement = choose_label_pos(&geometry, [80.0, 28.0], &[], &[]);
    assert_point_close(
        placement.center,
        [43.0, 0.0],
        EPS,
        "first candidate is the arc midpoint",
    );
    assert_eq!(placement.rect, Rect::from_center([43.0, 0.0], [80.0, 28.0]));
    assert_eq!(placement.t, 0.5);
    assert_eq!(placement.offset, 0.0);
    assert_eq!(placement.overlap_area, 0.0);
    assert!(placement.is_free());
}

#[test]
fn choose_label_pos_avoids_obstacle_and_reports_zero_overlap() {
    let geometry = build_path_geometry(
        [0.0, 0.0],
        [100.0, 0.0],
        PathShape::Angular,
        PathRouting::Over,
        0.0,
        &[],
        &[],
    );
    let obstacle = Rect::new(30.0, -20.0, 60.0, 40.0);
    let placement = choose_label_pos(&geometry, [80.0, 28.0], &[obstacle], &[]);
    assert!(placement.is_free(), "a free candidate must be found");
    assert_eq!(placement.overlap_area, 0.0);
    assert_eq!(placement.offset, 64.0);
    assert_eq!(placement.t, 0.5);
    assert_point_close(
        placement.center,
        [43.0, 64.0],
        EPS,
        "first free candidate is 64 px along the normal",
    );
    assert_eq!(placement.rect.overlap_area(&obstacle, LABEL_MARGIN), 0.0);
}

#[test]
fn choose_label_pos_avoids_already_placed_labels() {
    let geometry = build_path_geometry(
        [0.0, 0.0],
        [100.0, 0.0],
        PathShape::Angular,
        PathRouting::Over,
        0.0,
        &[],
        &[],
    );
    let placed = [Rect::from_center([43.0, 0.0], [80.0, 28.0])];
    let placement = choose_label_pos(&geometry, [80.0, 28.0], &[], &placed);
    assert!(placement.is_free());
    assert_eq!(placement.offset, 44.0);
    assert_eq!(placement.t, 0.5);
    assert_point_close(
        placement.center,
        [43.0, 44.0],
        EPS,
        "next free candidate after the occupied midpoint",
    );
    assert_eq!(placement.rect.overlap_area(&placed[0], LABEL_MARGIN), 0.0);
}

#[test]
fn choose_label_pos_falls_back_to_minimum_overlap_candidate() {
    let geometry = build_path_geometry(
        [0.0, 0.0],
        [100.0, 0.0],
        PathShape::Angular,
        PathRouting::Over,
        0.0,
        &[],
        &[],
    );
    let huge = Rect::new(-1000.0, -1000.0, 3000.0, 3000.0);
    let placement = choose_label_pos(&geometry, [80.0, 28.0], &[huge], &[]);
    assert!(
        !placement.is_free(),
        "fully occupied area yields a fallback"
    );
    assert!(placement.overlap_area > 0.0);
    assert_close(
        placement.overlap_area,
        placement.rect.overlap_area(&huge, LABEL_MARGIN),
        EPS,
        "overlap equals the candidate rectangle overlap",
    );
    assert_close(placement.overlap_area, 92.0 * 40.0, EPS, "80+2*6 by 28+2*6");
    assert_eq!(placement.offset, 0.0);
    assert_eq!(placement.t, 0.5);
    assert_point_close(
        placement.center,
        [43.0, 0.0],
        EPS,
        "ties keep the first candidate found",
    );
}

#[test]
fn layout_path_labels_places_free_non_overlapping_labels() {
    let atlas = label_project();
    let labels = layout_path_labels(&atlas);
    assert_eq!(labels.len(), 2, "the path with a missing anchor is skipped");
    assert_eq!(labels[0].path_id, PathId::from("way-ab"));
    assert_eq!(labels[1].path_id, PathId::from("way-cd"));
    let obstacles = label_obstacles(&atlas);
    assert_eq!(obstacles.len(), 5, "four location cards and one note");
    for label in &labels {
        assert!(
            label.is_free(),
            "label {} must find a free position",
            label.path_id
        );
        assert_eq!(label.overlap_area, 0.0);
        assert_point_close(
            label.center,
            label.rect.center(),
            EPS,
            "center matches rect",
        );
        assert_eq!(label.rect.width, label.size[0]);
        assert_eq!(label.rect.height, label.size[1]);
        for obstacle in &obstacles {
            assert_eq!(
                label.rect.overlap_area(obstacle, LABEL_MARGIN),
                0.0,
                "label {} must not overlap cards/notes",
                label.path_id
            );
        }
    }
    assert_eq!(
        labels[0].rect.overlap_area(&labels[1].rect, LABEL_MARGIN),
        0.0,
        "placed labels must not overlap each other"
    );
    let expected_size = estimate_label_size(&atlas.paths[0].name, &atlas.paths[0].duration);
    assert_eq!(labels[0].size, expected_size);
    assert_eq!(labels[0].rect.width, expected_size[0]);
    assert_eq!(labels[0].rect.height, LABEL_HEIGHT);
}

#[test]
fn choose_path_label_pos_and_custom_sizes_follow_the_project() {
    let atlas = label_project();
    let placement = choose_path_label_pos(&atlas, &atlas.paths[0], [145.0, LABEL_HEIGHT], &[])
        .expect("valid path yields a placement");
    assert!(placement.is_free());
    assert_eq!(placement.overlap_area, 0.0);
    let labels = layout_path_labels(&atlas);
    assert_point_close(
        placement.center,
        labels[0].center,
        EPS,
        "choose_path_label_pos agrees with layout_path_labels",
    );
    assert!(
        choose_path_label_pos(&atlas, &atlas.paths[1], [145.0, LABEL_HEIGHT], &[]).is_none(),
        "path with a missing anchor yields no label"
    );

    let custom = layout_path_labels_with(&atlas, |_| [120.0, 30.0]);
    assert_eq!(custom.len(), 2);
    for label in &custom {
        assert_eq!(label.size, [120.0, 30.0]);
        assert_eq!(label.rect.width, 120.0);
        assert_eq!(label.rect.height, 30.0);
        assert!(label.is_free());
    }
}

// ---------------------------------------------------------------------------
// Hit-test
// ---------------------------------------------------------------------------

#[test]
fn hit_test_anchor_location_note_path_and_labels_find_objects() {
    let hit = hit_project();
    assert_eq!(
        hit_test_anchor(&hit, [200.0, 150.0]),
        Some((AnchorId::from("pin-base"), LocationId::from("loc-base")))
    );
    assert_eq!(hit_test_anchor(&hit, [10.0, 10.0]), None);
    assert_eq!(
        hit_test_location(&hit, [150.0, 120.0]),
        Some(LocationId::from("loc-base"))
    );
    assert_eq!(
        hit_test_location(&hit, [450.0, 150.0]),
        Some(LocationId::from("loc-other"))
    );
    assert_eq!(hit_test_location(&hit, [50.0, 50.0]), None);
    assert_eq!(
        hit_test_location(&hit, [95.0, 95.0]),
        Some(LocationId::from("loc-base")),
        "frame padding belongs to the card"
    );

    let z = z_project();
    assert_eq!(
        hit_test_note(&z, [240.0, 150.0]),
        Some(NoteId::from("note-a"))
    );
    assert_eq!(hit_test_note(&z, [10.0, 10.0]), None);

    let flex = &hit.paths[0];
    let geometry = path_geometry(&hit, flex).expect("flex geometry");
    assert_eq!(
        hit_test_path(&hit, geometry.midpoint(), PATH_HIT_TOLERANCE),
        Some(PathId::from("way-flex"))
    );
    assert_eq!(hit_test_path(&hit, [0.0, 0.0], PATH_HIT_TOLERANCE), None);

    let labels = layout_path_labels(&z);
    assert_eq!(labels.len(), 1);
    assert_eq!(
        hit_test_path_labels(&labels, labels[0].center),
        Some(PathId::from("way-line"))
    );
    assert_eq!(hit_test_path_labels(&labels, [0.0, 0.0]), None);
}

#[test]
fn hit_test_path_labels_prefers_later_label() {
    let labels = [
        PathLabel {
            path_id: PathId::from("way-first"),
            center: [50.0, 50.0],
            rect: Rect::from_center([50.0, 50.0], [80.0, 28.0]),
            size: [80.0, 28.0],
            overlap_area: 0.0,
        },
        PathLabel {
            path_id: PathId::from("way-second"),
            center: [60.0, 50.0],
            rect: Rect::from_center([60.0, 50.0], [80.0, 28.0]),
            size: [80.0, 28.0],
            overlap_area: 0.0,
        },
    ];
    assert_eq!(
        hit_test_path_labels(&labels, [55.0, 50.0]),
        Some(PathId::from("way-second"))
    );
    assert_eq!(hit_test_path_labels(&labels, [0.0, 0.0]), None);
}

#[test]
fn hit_test_resize_handle_requires_selected_location() {
    let atlas = hit_project();
    let base = LocationId::from("loc-base");
    let other = LocationId::from("loc-other");
    assert_eq!(
        hit_test_resize_handle(&atlas, Some(&base), [300.0, 200.0]),
        Some(base.clone())
    );
    assert_eq!(
        hit_test_resize_handle(&atlas, Some(&base), [308.0, 200.0]),
        Some(base.clone()),
        "8 px away is within RESIZE_HANDLE_RADIUS"
    );
    assert_eq!(
        hit_test_resize_handle(&atlas, Some(&base), [312.0, 200.0]),
        Some(base.clone()),
        "exactly 12 px is inside"
    );
    assert_eq!(
        hit_test_resize_handle(&atlas, Some(&base), [313.0, 200.0]),
        None,
        "13 px is outside"
    );
    assert_eq!(
        hit_test_resize_handle(&atlas, Some(&other), [300.0, 200.0]),
        None,
        "only the selected location exposes its handle"
    );
    assert_eq!(hit_test_resize_handle(&atlas, None, [300.0, 200.0]), None);
}

#[test]
fn hit_test_waypoint_markers_respect_selection_and_shape() {
    let mut atlas = hit_project();
    let flex_id = PathId::from("way-flex");
    let a = [200.0, 150.0];
    let b = [400.0, 150.0];
    let defaults = resolved_waypoint_positions(a, b, PathShape::Flex, &atlas.paths[0].waypoints);
    assert_eq!(defaults.len(), 2);
    assert_eq!(
        hit_test_waypoint(&atlas, Some(&flex_id), defaults[0]),
        Some((flex_id.clone(), 0))
    );
    assert_eq!(
        hit_test_waypoint(&atlas, Some(&flex_id), defaults[1]),
        Some((flex_id.clone(), 1))
    );
    assert_eq!(
        hit_test_waypoint(&atlas, None, defaults[0]),
        None,
        "markers are hit only for the selected path"
    );
    assert_eq!(
        hit_test_waypoint(&atlas, Some(&PathId::from("way-missing")), defaults[0]),
        None
    );

    atlas.paths[0].shape = PathShape::Curved;
    atlas.paths[0].waypoints = default_flex_waypoints();
    assert_eq!(
        hit_test_waypoint(&atlas, Some(&flex_id), defaults[0]),
        None,
        "Curved hides waypoint markers"
    );
    atlas.paths[0].shape = PathShape::Flex;
    atlas.paths[0].routing = PathRouting::Around;
    assert_eq!(
        hit_test_waypoint(&atlas, Some(&flex_id), defaults[0]),
        None,
        "Around routing hides waypoint markers"
    );

    atlas.paths[0].routing = PathRouting::Over;
    atlas.paths[0].shape = PathShape::Angular;
    atlas.paths[0].waypoints = vec![
        PathWaypoint {
            along: 0.25,
            across: 0.1,
        },
        PathWaypoint {
            along: 0.75,
            across: -0.1,
        },
    ];
    let stored = resolved_waypoint_positions(a, b, PathShape::Angular, &atlas.paths[0].waypoints);
    assert_eq!(stored.len(), 2);
    assert_eq!(
        hit_test_waypoint(&atlas, Some(&flex_id), stored[1]),
        Some((flex_id.clone(), 1))
    );
    assert_eq!(hit_test_waypoint(&atlas, Some(&flex_id), [0.0, 0.0]), None);
}

#[test]
fn hit_test_priority_handle_over_waypoint_over_anchor_over_label() {
    let atlas = hit_project();
    let loc_base = LocationId::from("loc-base");
    let flex_id = PathId::from("way-flex");
    let flex = &atlas.paths[0];
    let a = anchor_world_pos_by_id(&atlas, &flex.from).expect("source anchor");
    let b = anchor_world_pos_by_id(&atlas, &flex.to).expect("target anchor");
    let waypoints = resolved_waypoint_positions(a, b, PathShape::Flex, &flex.waypoints);
    assert_eq!(waypoints.len(), 2, "Flex uses two default waypoints");
    let handle = [300.0, 200.0];

    assert_eq!(
        hit_test(&atlas, handle, Some(&loc_base), Some(&flex_id)),
        Some(HitTarget::ResizeHandle {
            location_id: loc_base.clone(),
        }),
        "resize handle of the selected location has the highest priority"
    );
    assert_eq!(
        hit_test(&atlas, handle, None, Some(&flex_id)),
        Some(HitTarget::Anchor {
            anchor_id: AnchorId::from("pin-corner"),
            location_id: loc_base.clone(),
        }),
        "without a selected location the coincident anchor wins"
    );
    assert_eq!(
        hit_test(&atlas, waypoints[0], None, Some(&flex_id)),
        Some(HitTarget::Waypoint {
            path_id: flex_id.clone(),
            index: 0,
        }),
        "waypoint marker of the selected path beats the coincident anchor"
    );
    assert_eq!(
        hit_test(&atlas, waypoints[0], None, None),
        Some(HitTarget::Anchor {
            anchor_id: AnchorId::from("pin-wp"),
            location_id: loc_base.clone(),
        }),
        "without a selected path the anchor wins at the waypoint position"
    );

    let z = z_project();
    let labels = layout_path_labels(&z);
    assert_eq!(labels.len(), 1);
    assert!(labels[0].is_free());
    assert_eq!(
        hit_test(&z, labels[0].center, None, None),
        Some(HitTarget::PathLabel {
            path_id: PathId::from("way-line"),
        }),
        "label wins over the path line and card underneath"
    );
    assert_eq!(
        hit_test(&z, [200.0, 150.0], None, None),
        Some(HitTarget::Anchor {
            anchor_id: AnchorId::from("pin-a"),
            location_id: LocationId::from("loc-a"),
        }),
        "anchor at the path start wins over the path line"
    );
}

#[test]
fn hit_test_blocks_follow_z_index_and_tie_break() {
    let atlas = z_project();
    let point = [240.0, 150.0];
    let path_id = PathId::from("way-line");
    let note_id = NoteId::from("note-a");
    let loc_a = LocationId::from("loc-a");

    assert_eq!(
        hit_test(&atlas, point, None, None),
        Some(HitTarget::Path {
            path_id: path_id.clone(),
        }),
        "default path z=5 is above blocks"
    );

    let mut note_on_top = atlas.clone();
    note_on_top.notes[0].z_index = 10;
    assert_eq!(
        hit_test(&note_on_top, point, None, None),
        Some(HitTarget::Note {
            note_id: note_id.clone(),
        }),
        "note with higher z wins over the path"
    );

    let mut path_ties_note = note_on_top.clone();
    path_ties_note.paths[0].z_index = 10;
    assert_eq!(
        hit_test(&path_ties_note, point, None, None),
        Some(HitTarget::Path {
            path_id: path_id.clone(),
        }),
        "equal z: path wins over note"
    );

    let mut location_on_top = path_ties_note.clone();
    location_on_top.locations[0].z_index = 20;
    assert_eq!(
        hit_test(&location_on_top, point, None, None),
        Some(HitTarget::Location {
            location_id: loc_a.clone(),
        }),
        "location with the highest z wins"
    );

    let mut all_zero = atlas.clone();
    all_zero.paths[0].z_index = 0;
    all_zero.notes[0].z_index = 0;
    all_zero.locations[0].z_index = 0;
    assert_eq!(
        hit_test(&all_zero, point, None, None),
        Some(HitTarget::Path {
            path_id: path_id.clone(),
        }),
        "equal z: path > note > location"
    );

    let mut path_below = all_zero.clone();
    path_below.paths[0].z_index = -1;
    assert_eq!(
        hit_test(&path_below, point, None, None),
        Some(HitTarget::Note {
            note_id: note_id.clone(),
        }),
        "equal z: note > location"
    );

    let mut location_above_note = path_below.clone();
    location_above_note.locations[0].z_index = 1;
    assert_eq!(
        hit_test(&location_above_note, point, None, None),
        Some(HitTarget::Location {
            location_id: loc_a.clone(),
        }),
        "location with higher z wins over note"
    );
}

#[test]
fn hit_test_equal_z_same_type_prefers_later_array_item() {
    let locations = vec![
        location("loc-first", 0.0, 0.0, 200.0, 2.0, Vec::new()),
        location("loc-second", 50.0, 0.0, 200.0, 2.0, Vec::new()),
    ];
    let locations_project = project(locations, Vec::new(), Vec::new());
    // Карточки first [-7..207]×[-7..191] и second [43..257]×[-7..191]: [100, 50] внутри обеих.
    assert_eq!(
        hit_test_location(&locations_project, [100.0, 50.0]),
        Some(LocationId::from("loc-second"))
    );
    assert_eq!(
        hit_test(&locations_project, [100.0, 50.0], None, None),
        Some(HitTarget::Location {
            location_id: LocationId::from("loc-second"),
        })
    );

    let notes_project = project(
        Vec::new(),
        Vec::new(),
        vec![
            note("note-first", 0.0, 0.0, "a", 0),
            note("note-second", 100.0, 0.0, "b", 0),
        ],
    );
    assert_eq!(
        hit_test_note(&notes_project, [120.0, 60.0]),
        Some(NoteId::from("note-second"))
    );
    assert_eq!(
        hit_test(&notes_project, [120.0, 60.0], None, None),
        Some(HitTarget::Note {
            note_id: NoteId::from("note-second"),
        })
    );

    let paths_project = project(
        vec![
            location(
                "loc-a",
                0.0,
                0.0,
                100.0,
                1.0,
                vec![anchor("pin-a", 0.5, 0.5)],
            ),
            location(
                "loc-b",
                400.0,
                0.0,
                100.0,
                1.0,
                vec![anchor("pin-b", 0.5, 0.5)],
            ),
        ],
        vec![
            shaped_path(
                "way-first",
                "pin-a",
                "pin-b",
                PathShape::Angular,
                PathRouting::Over,
            ),
            shaped_path(
                "way-second",
                "pin-a",
                "pin-b",
                PathShape::Angular,
                PathRouting::Over,
            ),
        ],
        Vec::new(),
    );
    // Оба пути идут по y = 50 из [50, 50] в кончик [436, 50]; [350, 50] вне подписей и якорей.
    assert_eq!(
        hit_test_path(&paths_project, [350.0, 50.0], PATH_HIT_TOLERANCE),
        Some(PathId::from("way-second"))
    );
    assert_eq!(
        hit_test(&paths_project, [350.0, 50.0], None, None),
        Some(HitTarget::Path {
            path_id: PathId::from("way-second"),
        })
    );
}

#[test]
fn hit_test_path_handles_all_shapes_and_tolerance() {
    let mut atlas = hit_project();
    let flex_id = PathId::from("way-flex");
    let flex_geometry = path_geometry(&atlas, &atlas.paths[0]).expect("flex geometry");
    assert_eq!(
        hit_test_path(&atlas, flex_geometry.midpoint(), PATH_HIT_TOLERANCE),
        Some(flex_id.clone())
    );
    atlas.paths[0].shape = PathShape::Curved;
    let curved_geometry = path_geometry(&atlas, &atlas.paths[0]).expect("curved geometry");
    assert_eq!(
        hit_test_path(&atlas, curved_geometry.midpoint(), PATH_HIT_TOLERANCE),
        Some(flex_id.clone())
    );
    atlas.paths[0].shape = PathShape::Angular;
    let angular_geometry = path_geometry(&atlas, &atlas.paths[0]).expect("angular geometry");
    assert_eq!(
        hit_test_path(&atlas, angular_geometry.midpoint(), PATH_HIT_TOLERANCE),
        Some(flex_id.clone())
    );
    assert_eq!(hit_test_path(&atlas, [0.0, 0.0], PATH_HIT_TOLERANCE), None);

    let straight = z_project();
    let line_id = PathId::from("way-line");
    assert_eq!(
        hit_test_path(&straight, [300.0, 159.5], PATH_HIT_TOLERANCE),
        Some(line_id.clone()),
        "9.5 px off the line is a hit"
    );
    assert_eq!(
        hit_test_path(&straight, [300.0, 160.5], PATH_HIT_TOLERANCE),
        None,
        "10.5 px off the line is outside the 10 px tolerance"
    );
}

// ---------------------------------------------------------------------------
// Z-order подписей и hit_test_with_labels (F-02, F-05)
// ---------------------------------------------------------------------------

#[test]
fn label_z_order_lets_higher_block_cover_prepared_label() {
    let base = z_project();
    let labels = layout_path_labels(&base);
    assert_eq!(labels.len(), 1);
    let label = &labels[0];
    let point = label.center;
    let line_id = PathId::from("way-line");
    assert_eq!(
        hit_test_with_labels(&base, point, None, None, &labels),
        Some(HitTarget::PathLabel {
            path_id: line_id.clone(),
        }),
        "label is hit above its own line when nothing covers it"
    );

    // Заметка с z_index выше пути перекрывает подпись.
    let mut note_above = base.clone();
    let note_cover = note(
        "note-cover",
        point[0] - 100.0,
        point[1] - 40.0,
        "Перекрывает подпись",
        10,
    );
    note_above.notes.push(note_cover);
    assert_eq!(
        hit_test_with_labels(&note_above, point, None, None, &labels),
        Some(HitTarget::Note {
            note_id: NoteId::from("note-cover"),
        }),
        "note with z_index 10 above path z_index 5 must win over the label"
    );
    note_above.notes[1].z_index = 0;
    assert_eq!(
        hit_test_with_labels(&note_above, point, None, None, &labels),
        Some(HitTarget::PathLabel {
            path_id: line_id.clone(),
        }),
        "label inherits path z_index 5 and beats a z_index 0 note"
    );
    note_above.notes[1].z_index = 5;
    assert_eq!(
        hit_test_with_labels(&note_above, point, None, None, &labels),
        Some(HitTarget::PathLabel {
            path_id: line_id.clone(),
        }),
        "at equal z_index the path label beats the note"
    );
    note_above.notes[1].z_index = 6;
    assert_eq!(
        hit_test_with_labels(&note_above, point, None, None, &labels),
        Some(HitTarget::Note {
            note_id: NoteId::from("note-cover"),
        }),
        "note with z_index 6 above path z_index 5 wins"
    );

    // Локация с z_index выше пути перекрывает подпись.
    let mut location_above = base.clone();
    location_above.locations.push(location(
        "loc-cover",
        point[0] - 130.0,
        point[1] - 40.0,
        200.0,
        2.0,
        Vec::new(),
    ));
    location_above.locations[2].z_index = 10;
    assert_eq!(
        hit_test_with_labels(&location_above, point, None, None, &labels),
        Some(HitTarget::Location {
            location_id: LocationId::from("loc-cover"),
        }),
        "location with z_index 10 above path z_index 5 must win over the label"
    );
    location_above.locations[2].z_index = 0;
    assert_eq!(
        hit_test_with_labels(&location_above, point, None, None, &labels),
        Some(HitTarget::PathLabel {
            path_id: line_id.clone(),
        }),
        "label with path z_index 5 beats a z_index 0 location"
    );
    location_above.paths[0].z_index = 0;
    assert_eq!(
        hit_test_with_labels(&location_above, point, None, None, &labels),
        Some(HitTarget::PathLabel {
            path_id: line_id.clone(),
        }),
        "at equal z_index the path label beats the location"
    );
    location_above.locations[2].z_index = 1;
    assert_eq!(
        hit_test_with_labels(&location_above, point, None, None, &labels),
        Some(HitTarget::Location {
            location_id: LocationId::from("loc-cover"),
        }),
        "location with z_index 1 above path z_index 0 wins"
    );
}

#[test]
fn overlapping_labels_follow_path_z_index_and_array_order() {
    let mut atlas = project(
        vec![
            location(
                "loc-a",
                0.0,
                0.0,
                100.0,
                1.0,
                vec![anchor("pin-a", 0.5, 0.5)],
            ),
            location(
                "loc-b",
                400.0,
                0.0,
                100.0,
                1.0,
                vec![anchor("pin-b", 0.5, 0.5)],
            ),
        ],
        vec![
            shaped_path(
                "way-first",
                "pin-a",
                "pin-b",
                PathShape::Angular,
                PathRouting::Over,
            ),
            shaped_path(
                "way-second",
                "pin-a",
                "pin-b",
                PathShape::Angular,
                PathRouting::Over,
            ),
        ],
        Vec::new(),
    );
    let point = [350.0, 50.0];
    let make_label = |id: &str| PathLabel {
        path_id: PathId::from(id),
        center: point,
        rect: Rect::from_center(point, [80.0, 28.0]),
        size: [80.0, 28.0],
        overlap_area: 0.0,
    };
    let first = make_label("way-first");
    let second = make_label("way-second");
    let second_first = [second.clone(), first.clone()];

    assert_eq!(
        hit_test_path_labels(&second_first, point),
        Some(PathId::from("way-first")),
        "list-only helper keeps reverse label order"
    );
    assert_eq!(
        hit_test_path_labels_in_project(&atlas, &second_first, point),
        Some(PathId::from("way-second")),
        "project-aware label hit ranks equal z_index by later path in the array"
    );
    // Равный z_index: побеждает путь, расположенный позже в массиве (way-second).
    assert_eq!(
        hit_test_with_labels(&atlas, point, None, None, &second_first),
        Some(HitTarget::PathLabel {
            path_id: PathId::from("way-second"),
        }),
        "equal z_index: later path in the array wins regardless of label list order"
    );
    // Больший z_index пути way-first важнее порядка массива и порядка подписей.
    atlas.paths[0].z_index = 10;
    assert_eq!(
        hit_test_with_labels(&atlas, point, None, None, &second_first),
        Some(HitTarget::PathLabel {
            path_id: PathId::from("way-first"),
        }),
        "higher path z_index wins over later array position"
    );
    atlas.paths[1].z_index = 10;
    assert_eq!(
        hit_test_with_labels(&atlas, point, None, None, &[first.clone(), second.clone()]),
        Some(HitTarget::PathLabel {
            path_id: PathId::from("way-second"),
        }),
        "equal z_index again prefers the later array item"
    );
    atlas.paths[1].z_index = 9;
    assert_eq!(
        hit_test_with_labels(&atlas, point, None, None, &[first.clone(), second.clone()]),
        Some(HitTarget::PathLabel {
            path_id: PathId::from("way-first"),
        }),
        "z_index 10 beats z_index 9"
    );
    assert_eq!(
        hit_test_path_labels_in_project(&atlas, &second_first, point),
        Some(PathId::from("way-first")),
        "project-aware label hit prefers higher path z_index"
    );

    // Подпись пути, отсутствующего в проекте, игнорируется; побеждает верхняя линия
    // (way-first, z_index = 10, выше way-second с z_index = 9).
    let ghost = make_label("way-ghost");
    assert_eq!(
        hit_test_with_labels(&atlas, point, None, None, &[ghost]),
        Some(HitTarget::Path {
            path_id: PathId::from("way-first"),
        }),
        "label of an unknown path is ignored and the higher-z path line wins"
    );
    assert_eq!(
        hit_test_path_labels_in_project(&atlas, &[make_label("way-ghost")], point),
        None,
        "labels of unknown paths are ignored by the project-aware helper"
    );
    // Собственная подпись пути выше его линии при равном z_index.
    atlas.paths[0].z_index = 5;
    atlas.paths[1].z_index = 5;
    let mut single = atlas.clone();
    single.paths.truncate(1);
    assert_eq!(
        hit_test_with_labels(&single, point, None, None, &[first]),
        Some(HitTarget::PathLabel {
            path_id: PathId::from("way-first"),
        }),
        "label subtype ranks above its own path line at equal z_index"
    );
}

#[test]
fn hit_test_with_labels_uses_the_same_priority_chain_as_hit_test() {
    let atlas = hit_project();
    let loc_base = LocationId::from("loc-base");
    let flex_id = PathId::from("way-flex");
    let flex = &atlas.paths[0];
    let a = anchor_world_pos_by_id(&atlas, &flex.from).expect("source anchor");
    let b = anchor_world_pos_by_id(&atlas, &flex.to).expect("target anchor");
    let waypoints = resolved_waypoint_positions(a, b, PathShape::Flex, &flex.waypoints);
    let labels = layout_path_labels(&atlas);
    assert_eq!(labels.len(), 1);
    let label_point = labels[0].center;
    let handle = [300.0, 200.0];

    let checks = [
        (
            "resize handle",
            handle,
            Some(&loc_base),
            Some(&flex_id),
            Some(HitTarget::ResizeHandle {
                location_id: loc_base.clone(),
            }),
        ),
        (
            "waypoint",
            waypoints[0],
            None,
            Some(&flex_id),
            Some(HitTarget::Waypoint {
                path_id: flex_id.clone(),
                index: 0,
            }),
        ),
        (
            "anchor",
            a,
            None,
            Some(&flex_id),
            Some(HitTarget::Anchor {
                anchor_id: AnchorId::from("pin-base"),
                location_id: loc_base.clone(),
            }),
        ),
        (
            "label",
            label_point,
            None,
            None,
            Some(HitTarget::PathLabel {
                path_id: flex_id.clone(),
            }),
        ),
    ];
    for (name, point, selected_location, selected_path, expected) in checks {
        let via_default = hit_test(&atlas, point, selected_location, selected_path);
        let via_prepared =
            hit_test_with_labels(&atlas, point, selected_location, selected_path, &labels);
        assert_eq!(via_default, expected, "hit_test at {name}");
        assert_eq!(via_prepared, expected, "hit_test_with_labels at {name}");
        assert_eq!(
            via_prepared, via_default,
            "both entry points agree at {name}"
        );
    }

    // Блок/линия пути: оба входа возвращают путь при одинаковых подписях.
    let z = z_project();
    let z_labels = layout_path_labels(&z);
    let expected_path = Some(HitTarget::Path {
        path_id: PathId::from("way-line"),
    });
    assert_eq!(
        hit_test(&z, [240.0, 150.0], None, None),
        expected_path,
        "hit_test returns the path above lower blocks"
    );
    assert_eq!(
        hit_test_with_labels(&z, [240.0, 150.0], None, None, &z_labels),
        expected_path,
        "hit_test_with_labels returns the path above lower blocks"
    );

    // Подготовленная (измеренная) подпись не перебивает ручку, waypoint и якорь.
    let custom = PathLabel {
        path_id: flex_id.clone(),
        center: [250.0, 160.0],
        rect: Rect::from_center([250.0, 160.0], [300.0, 120.0]),
        size: [300.0, 120.0],
        overlap_area: 0.0,
    };
    assert_eq!(
        hit_test_with_labels(
            &atlas,
            handle,
            Some(&loc_base),
            Some(&flex_id),
            std::slice::from_ref(&custom),
        ),
        Some(HitTarget::ResizeHandle {
            location_id: loc_base.clone(),
        }),
        "resize handle stays above a prepared label"
    );
    assert_eq!(
        hit_test_with_labels(
            &atlas,
            waypoints[0],
            None,
            Some(&flex_id),
            std::slice::from_ref(&custom),
        ),
        Some(HitTarget::Waypoint {
            path_id: flex_id.clone(),
            index: 0,
        }),
        "waypoint stays above a prepared label"
    );
    assert_eq!(
        hit_test_with_labels(&atlas, a, None, None, std::slice::from_ref(&custom)),
        Some(HitTarget::Anchor {
            anchor_id: AnchorId::from("pin-base"),
            location_id: loc_base.clone(),
        }),
        "anchor stays above a prepared label"
    );
    // В точке без оверлеев подготовленная подпись перекрывает линию пути и карточку.
    assert_eq!(
        hit_test_with_labels(&atlas, [250.0, 160.0], None, None, &[custom]),
        Some(HitTarget::PathLabel {
            path_id: flex_id.clone(),
        }),
        "prepared label is hit above the path line and location card"
    );
}

#[test]
fn reverse_arrow_sits_arrow_gap_from_start_and_points_to_start_for_all_shapes() {
    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        let geometry = build_path_geometry(
            [0.0, 0.0],
            [320.0, 0.0],
            shape,
            PathRouting::Over,
            0.15,
            &[],
            &[],
        );
        let (tip, dir) = geometry
            .reverse_arrow()
            .unwrap_or_else(|| panic!("{shape:?} must have a reverse arrow"));
        assert_close(dist(tip, [0.0, 0.0]), ARROW_GAP, 1e-3, "reverse tip gap");
        assert_close(
            dist(geometry.tip, [320.0, 0.0]),
            ARROW_GAP,
            1e-3,
            "forward tip gap",
        );
        assert!(tip[0] > 0.0, "{shape:?}: reverse tip lies inside the path");
        assert!(
            dir[0] < -0.5,
            "{shape:?}: reverse arrow points back to A, dir={dir:?}"
        );
        let core = geometry.reverse_arrow_core().expect("reverse core");
        let casing = geometry.reverse_arrow_casing().expect("reverse casing");
        assert_point_close(core[0], tip, 1e-4, "reverse core starts at tip");
        assert_point_close(casing[0], tip, 1e-4, "reverse casing starts at tip");
    }

    // Very short path: the reverse arrow stays within half the path length.
    let short = build_path_geometry(
        [0.0, 0.0],
        [12.0, 0.0],
        PathShape::Curved,
        PathRouting::Over,
        0.0,
        &[],
        &[],
    );
    let (tip, _) = short.reverse_arrow().expect("short reverse arrow");
    assert!(dist(tip, [0.0, 0.0]) <= short.length() * 0.5 + 1e-3);
}

// ---------------------------------------------------------------------------
// QA: размеры заметки, ручка ресайза и hit-test
// ---------------------------------------------------------------------------

#[test]
fn qa_note_width_height_rect_handle_and_hit_test() {
    // Ширина: clamp [MIN_NOTE_WIDTH, MAX_NOTE_WIDTH], неконечная — дефолт.
    let mut sized = note("note-sized", 40.0, 60.0, "коротко", 0);
    assert_eq!(note_width(&sized), NOTE_DEFAULT_WIDTH);
    assert_eq!(NOTE_WIDTH, NOTE_DEFAULT_WIDTH);
    for (raw, expected) in [
        (50.0_f32, MIN_NOTE_WIDTH),
        (MIN_NOTE_WIDTH, MIN_NOTE_WIDTH),
        (320.0, 320.0),
        (MAX_NOTE_WIDTH, MAX_NOTE_WIDTH),
        (9_999.0, MAX_NOTE_WIDTH),
        (f32::NAN, NOTE_DEFAULT_WIDTH),
        (f32::INFINITY, NOTE_DEFAULT_WIDTH),
        (f32::NEG_INFINITY, NOTE_DEFAULT_WIDTH),
    ] {
        sized.width = raw;
        assert_eq!(note_width(&sized), expected, "width={raw}");
    }

    // Явная высота: max(required, explicit, MIN), неконечная игнорируется.
    let short = note("note-short", 10.0, 20.0, "коротко", 0);
    let required = NOTE_BASE_HEIGHT + NOTE_MIN_TEXT_HEIGHT;
    assert_close(
        note_height(&short),
        required,
        1.0e-4,
        "short required height",
    );
    sized = short.clone();
    sized.height = Some(300.0);
    assert_close(
        note_height(&sized),
        300.0,
        1.0e-4,
        "explicit height above required",
    );
    sized.height = Some(40.0);
    assert_close(
        note_height(&sized),
        required,
        1.0e-4,
        "explicit below required is ignored by max",
    );
    sized.height = Some(5_000.0);
    assert_close(
        note_height(&sized),
        MAX_NOTE_HEIGHT,
        1.0e-4,
        "explicit height clamps max",
    );
    sized.height = Some(f32::NAN);
    assert_close(
        note_height(&sized),
        required,
        1.0e-4,
        "non-finite explicit ignored",
    );
    sized.height = Some(f32::INFINITY);
    assert_close(
        note_height(&sized),
        required,
        1.0e-4,
        "infinite explicit ignored",
    );
    assert!(
        MIN_NOTE_HEIGHT <= required,
        "minimum card height fits required chrome+text"
    );

    // Сужение увеличивает требуемую высоту (больше переносов), расширение уменьшает.
    let long_text = "а".repeat(NOTE_TEXT_CHARS_PER_LINE * 3);
    let mut long = note("note-long", 0.0, 0.0, &long_text, 0);
    assert_eq!(note_width(&long), NOTE_DEFAULT_WIDTH);
    let default_height = note_height(&long);
    long.width = MIN_NOTE_WIDTH;
    let narrow_height = note_height(&long);
    long.width = MAX_NOTE_WIDTH;
    let wide_height = note_height(&long);
    assert!(
        narrow_height > default_height && default_height > wide_height,
        "narrow={narrow_height}, default={default_height}, wide={wide_height}"
    );

    // Прямоугольник заметки учитывает width и height (правый нижний угол = max).
    long.width = 320.0;
    long.height = Some(260.0);
    let rect = note_rect(&long);
    assert_eq!(rect, Rect::new(0.0, 0.0, 320.0, note_height(&long)));
    assert_close(rect.width, 320.0, 1.0e-4, "width in note_rect");
    assert_close(rect.height, 260.0, 1.0e-4, "explicit height in note_rect");
    assert_point_close(rect.max(), [320.0, 260.0], 1.0e-4, "rect max");

    // Канонический горизонтальный отступ текста заметки живёт в model.
    assert_eq!(NOTE_PAD_X, 14.0);
    assert_eq!(crate::canvas::layout::NOTE_PAD_X, NOTE_PAD_X);
}

#[test]
fn qa_hit_test_with_labels_and_note_heights_uses_measured_note_height() {
    let mut base = note("note-measured", 100.0, 100.0, "коротко", 0);
    let note_id = base.id.clone();
    let atlas = project(Vec::new(), Vec::new(), vec![base.clone()]);
    let labels = layout_path_labels(&atlas);
    let estimated_bottom = note_rect(&base).bottom();
    let measured_height = 320.0_f32;
    let mut measured = std::collections::HashMap::new();
    measured.insert(note_id.clone(), measured_height);
    let below_estimated_inside_measured = [150.0, estimated_bottom + 20.0];
    assert!(below_estimated_inside_measured[1] < 100.0 + measured_height);

    // Точка ниже оценки, но внутри измеренной карточки: нужна измеренная высота.
    assert_eq!(
        hit_test_with_labels(&atlas, below_estimated_inside_measured, None, None, &labels),
        None,
        "estimate must miss the lower measured-only part"
    );
    assert_eq!(
        hit_test_with_labels_and_note_heights(
            &atlas,
            below_estimated_inside_measured,
            None,
            None,
            &labels,
            None
        ),
        None
    );
    assert_eq!(
        hit_test_with_labels_and_note_heights(
            &atlas,
            below_estimated_inside_measured,
            None,
            None,
            &labels,
            Some(&measured)
        ),
        Some(HitTarget::Note {
            note_id: note_id.clone()
        }),
        "measured height must make the lower part hittable"
    );

    // Внутри оценки попадают оба варианта.
    for hit in [
        hit_test_with_labels(&atlas, [150.0, 120.0], None, None, &labels),
        hit_test_with_labels_and_note_heights(
            &atlas,
            [150.0, 120.0],
            None,
            None,
            &labels,
            Some(&measured),
        ),
    ] {
        assert_eq!(
            hit,
            Some(HitTarget::Note {
                note_id: note_id.clone()
            })
        );
    }

    // За измеренной высотой и за шириной заметки попаданий нет.
    assert_eq!(
        hit_test_with_labels_and_note_heights(
            &atlas,
            [150.0, 100.0 + measured_height + 1.0],
            None,
            None,
            &labels,
            Some(&measured)
        ),
        None
    );
    assert_eq!(
        hit_test_with_labels_and_note_heights(
            &atlas,
            [100.0 + note_width(&base) + 1.0, 120.0],
            None,
            None,
            &labels,
            Some(&measured)
        ),
        None
    );

    // Неконечная/отсутствующая запись в карте откатывается к оценке note_rect.
    let mut invalid = std::collections::HashMap::new();
    invalid.insert(note_id.clone(), f32::NAN);
    assert_eq!(
        hit_test_with_labels_and_note_heights(
            &atlas,
            below_estimated_inside_measured,
            None,
            None,
            &labels,
            Some(&invalid)
        ),
        None,
        "NaN measured height must be ignored"
    );
    let empty: std::collections::HashMap<NoteId, f32> = std::collections::HashMap::new();
    assert_eq!(
        hit_test_with_labels_and_note_heights(
            &atlas,
            below_estimated_inside_measured,
            None,
            None,
            &labels,
            Some(&empty)
        ),
        None
    );

    // Измеренная карта важнее явной (короткой) высоты заметки.
    base.height = Some(180.0);
    let explicit_atlas = project(Vec::new(), Vec::new(), vec![base]);
    let point_between = [150.0, 100.0 + 220.0];
    assert_eq!(
        hit_test_with_labels(&explicit_atlas, point_between, None, None, &labels),
        None,
        "explicit height 180 (bottom 280) must miss y=320"
    );
    assert_eq!(
        hit_test_with_labels_and_note_heights(
            &explicit_atlas,
            point_between,
            None,
            None,
            &labels,
            Some(&measured)
        ),
        Some(HitTarget::Note { note_id }),
        "measured height 320 must override the stored explicit height"
    );
}

// ---------------------------------------------------------------------------
// QA: обход заметок, measured-высоты и скрытые объекты
// ---------------------------------------------------------------------------

fn hidden_group(id: &str) -> Group {
    Group {
        id: GroupId::from(id),
        name: id.to_owned(),
        color: GroupColor::Gold,
        parent_id: None,
        hidden: true,
        locked: false,
    }
}

fn note_obstacle_project() -> Project {
    project(
        vec![
            location(
                "loc-source",
                0.0,
                0.0,
                160.0,
                1.6,
                vec![anchor("pin-source", 1.0, 0.5)],
            ),
            location(
                "loc-target",
                520.0,
                0.0,
                160.0,
                1.6,
                vec![anchor("pin-target", 0.0, 0.5)],
            ),
        ],
        Vec::new(),
        vec![note("note-chord", 250.0, -40.0, "Заметка на пути", 0)],
    )
}

#[test]
fn around_obstacles_include_visible_notes_and_ignore_hidden_notes_and_cards() {
    let base = note_obstacle_project();
    let obstacle = note_rect(&base.notes[0]);
    let clearance = obstacle.inflate(ROUTE_CLEARANCE);
    assert!(
        strictly_inside(&clearance, [380.0, 50.0]),
        "the visible note must block the chord"
    );
    assert!(
        !strictly_inside(&clearance, [160.0, 50.0]) && !strictly_inside(&clearance, [520.0, 50.0]),
        "the path anchors must stay outside the note clearance"
    );

    let card_atlas = project(
        vec![
            location(
                "loc-source",
                0.0,
                0.0,
                160.0,
                1.6,
                vec![anchor("pin-source", 1.0, 0.5)],
            ),
            location(
                "loc-target",
                520.0,
                0.0,
                160.0,
                1.6,
                vec![anchor("pin-target", 0.0, 0.5)],
            ),
            location(
                "loc-block",
                250.0,
                -20.0,
                160.0,
                1.6,
                vec![anchor("pin-block", 0.5, 0.5)],
            ),
        ],
        Vec::new(),
        Vec::new(),
    );
    let block_clearance = location_frame_rect(&card_atlas.locations[2]).inflate(ROUTE_CLEARANCE);
    assert!(
        strictly_inside(&block_clearance, [380.0, 50.0]),
        "the foreign card must block the chord"
    );

    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        let way = shaped_path(
            "way-note",
            "pin-source",
            "pin-target",
            shape,
            PathRouting::Around,
        );
        let mut over = way.clone();
        over.routing = PathRouting::Over;
        let expected_over = path_geometry(&base, &over).expect("source and target anchors exist");

        // Видимая заметка — препятствие для Around, все формы обходят её с запасом.
        let visible = path_geometry(&base, &way).expect("anchors exist");
        assert_eq!(
            visible.routing,
            PathRouting::Around,
            "{shape:?} must detour around a visible note"
        );
        assert_eq!(visible.shape, shape);
        assert_samples_outside(&visible, &[clearance]);
        assert_close(
            dist(visible.tip, visible.target),
            ARROW_GAP,
            1.0e-2,
            "note detour keeps the arrow gap",
        );
        let deviation = visible
            .flatten(0.25)
            .iter()
            .map(|point| (point[1] - 50.0).abs())
            .fold(0.0f32, f32::max);
        assert!(
            deviation > 30.0,
            "{shape:?} must leave the chord to clear the visible note, deviation {deviation}"
        );

        // Явно скрытая заметка препятствием не считается.
        let mut hidden_note = base.clone();
        hidden_note.notes[0].hidden = true;
        let hidden_note_geometry = path_geometry(&hidden_note, &way).expect("anchors exist");
        assert_eq!(
            hidden_note_geometry.routing,
            PathRouting::Over,
            "{shape:?}: a single hidden note must not trigger Around"
        );
        assert_eq!(
            hidden_note_geometry, expected_over,
            "{shape:?}: hidden note geometry equals Over"
        );

        // Скрытость заметки наследуется от группы.
        let mut group_note = base.clone();
        group_note.notes[0].group_id = Some(GroupId::from("grp-hidden-note"));
        group_note.groups.push(hidden_group("grp-hidden-note"));
        let group_hidden_geometry = path_geometry(&group_note, &way).expect("anchors exist");
        assert_eq!(
            group_hidden_geometry, expected_over,
            "{shape:?}: group-hidden note must be ignored"
        );
        group_note.groups[0].hidden = false;
        let group_visible_geometry = path_geometry(&group_note, &way).expect("anchors exist");
        assert_eq!(
            group_visible_geometry, visible,
            "{shape:?}: a note in a visible group is an obstacle again"
        );

        // Видимая чужая локация — препятствие; скрытая (явно или группой) — нет.
        let visible_card = path_geometry(&card_atlas, &way).expect("anchors exist");
        assert_eq!(
            visible_card.routing,
            PathRouting::Around,
            "{shape:?} must detour around a visible foreign card"
        );
        assert_samples_outside(&visible_card, &[block_clearance]);
        let mut hidden_card = card_atlas.clone();
        hidden_card.locations[2].hidden = true;
        let hidden_card_geometry = path_geometry(&hidden_card, &way).expect("anchors exist");
        assert_eq!(
            hidden_card_geometry, expected_over,
            "{shape:?}: hidden foreign card must be ignored"
        );
        let mut group_card = card_atlas.clone();
        group_card.locations[2].group_id = Some(GroupId::from("grp-hidden-card"));
        group_card.groups.push(hidden_group("grp-hidden-card"));
        let group_card_geometry = path_geometry(&group_card, &way).expect("anchors exist");
        assert_eq!(
            group_card_geometry, expected_over,
            "{shape:?}: group-hidden foreign card must be ignored"
        );
    }
}

#[test]
fn around_uses_measured_note_height_and_hit_test_shares_measured_geometry() {
    let note_id = NoteId::from("note-measured");
    let mut atlas = project(
        vec![
            location(
                "loc-source",
                0.0,
                0.0,
                160.0,
                1.6,
                vec![anchor("pin-source", 1.0, 0.5)],
            ),
            location(
                "loc-target",
                520.0,
                0.0,
                160.0,
                1.6,
                vec![anchor("pin-target", 0.0, 0.5)],
            ),
        ],
        Vec::new(),
        vec![note("note-measured", 250.0, 0.0, "коротко", 0)],
    );
    let estimated_height = note_height(&atlas.notes[0]);
    let note_y = 50.0 - estimated_height - 40.0;
    atlas.notes[0].y = note_y;
    assert_close(
        note_rect(&atlas.notes[0]).bottom(),
        10.0,
        EPS,
        "estimated note bottom stays well above the chord",
    );
    let estimate_clearance = note_rect(&atlas.notes[0]).inflate(ROUTE_CLEARANCE);
    assert!(
        !strictly_inside(&estimate_clearance, [380.0, 50.0]),
        "the estimated note height must not block the chord"
    );

    let measured_height = 400.0;
    let measured_rect = Rect::new(250.0, note_y, NOTE_DEFAULT_WIDTH, measured_height);
    let measured_clearance = measured_rect.inflate(ROUTE_CLEARANCE);
    assert!(
        strictly_inside(&measured_clearance, [380.0, 50.0]),
        "the measured note height must block the chord"
    );
    let mut measured = std::collections::HashMap::new();
    measured.insert(note_id.clone(), measured_height);
    let mut nan_height = std::collections::HashMap::new();
    nan_height.insert(note_id.clone(), f32::NAN);
    let empty: std::collections::HashMap<NoteId, f32> = std::collections::HashMap::new();

    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        let way = shaped_path(
            "way-measured",
            "pin-source",
            "pin-target",
            shape,
            PathRouting::Around,
        );
        let estimate = path_geometry(&atlas, &way).expect("anchors exist");
        let estimate_deviation = estimate
            .flatten(0.25)
            .iter()
            .map(|point| (point[1] - 50.0).abs())
            .fold(0.0f32, f32::max);
        assert!(
            estimate_deviation <= 1.0,
            "{shape:?}: unmeasured estimate must leave the chord free, deviation {estimate_deviation}"
        );

        let measured_geometry =
            path_geometry_with_note_heights(&atlas, &way, Some(&measured)).expect("anchors exist");
        assert_eq!(
            measured_geometry.routing,
            PathRouting::Around,
            "{shape:?}: measured note height must make the chord blocked"
        );
        assert_eq!(measured_geometry.shape, shape);
        assert_samples_outside(&measured_geometry, &[measured_clearance]);
        assert_close(
            dist(measured_geometry.tip, measured_geometry.target),
            ARROW_GAP,
            1.0e-2,
            "measured-note detour keeps the arrow gap",
        );
        let measured_deviation = measured_geometry
            .flatten(0.25)
            .iter()
            .map(|point| (point[1] - 50.0).abs())
            .fold(0.0f32, f32::max);
        assert!(
            measured_deviation > 60.0,
            "{shape:?}: measured note detour must leave the chord, deviation {measured_deviation}"
        );
        assert_ne!(
            measured_geometry, estimate,
            "{shape:?}: measured height must change the geometry"
        );
        assert_eq!(
            measured_geometry,
            path_geometry_with_note_heights(&atlas, &way, Some(&measured)).expect("anchors exist"),
            "{shape:?}: measured geometry must be deterministic"
        );
        assert_eq!(
            path_geometry_with_note_heights(&atlas, &way, Some(&nan_height))
                .expect("anchors exist"),
            estimate,
            "{shape:?}: NaN measured height must fall back to the estimate"
        );
        assert_eq!(
            path_geometry_with_note_heights(&atlas, &way, Some(&empty)).expect("anchors exist"),
            estimate,
            "{shape:?}: missing measured height must fall back to the estimate"
        );
    }

    // Полный hit-test с картой высот обязан использовать ту же measured-геометрию Around.
    let way = shaped_path(
        "way-measured",
        "pin-source",
        "pin-target",
        PathShape::Angular,
        PathRouting::Around,
    );
    atlas.paths = vec![way.clone()];
    let measured_geometry =
        path_geometry_with_note_heights(&atlas, &way, Some(&measured)).expect("anchors exist");
    let probe = measured_geometry
        .sample(1.0)
        .into_iter()
        .max_by(|a, b| (a[1] - 50.0).abs().total_cmp(&(b[1] - 50.0).abs()))
        .expect("measured geometry has samples");
    assert!(
        (probe[1] - 50.0).abs() > PATH_HIT_TOLERANCE * 2.0,
        "probe must lie far from the straight chord: {probe:?}"
    );
    assert!(
        !measured_rect.contains(probe),
        "probe must not be inside the measured note rect: {probe:?}"
    );
    assert_eq!(
        hit_test_with_labels_note_heights_and_hidden(&atlas, probe, None, None, &[], None, false),
        None,
        "without measured heights the straight route misses the detour probe"
    );
    assert_eq!(
        hit_test_with_labels_note_heights_and_hidden(
            &atlas,
            probe,
            None,
            None,
            &[],
            Some(&measured),
            false
        ),
        Some(HitTarget::Path {
            path_id: way.id.clone()
        }),
        "hit-test must build Around geometry with the measured note height"
    );
}

#[test]
fn hit_test_excludes_hidden_locations_notes_anchors_and_handles_by_default() {
    let mut atlas = project(
        vec![
            location(
                "loc-hidden",
                100.0,
                100.0,
                200.0,
                2.0,
                vec![anchor("pin-hidden", 0.5, 0.5)],
            ),
            location(
                "loc-group-hidden",
                400.0,
                100.0,
                200.0,
                2.0,
                vec![anchor("pin-group", 0.5, 0.5)],
            ),
            location(
                "loc-visible",
                100.0,
                400.0,
                200.0,
                2.0,
                vec![anchor("pin-visible", 0.5, 0.5)],
            ),
        ],
        Vec::new(),
        vec![
            note("note-hidden", 100.0, 300.0, "Скрытая заметка", 0),
            note(
                "note-group-hidden",
                400.0,
                300.0,
                "Заметка скрытой группы",
                0,
            ),
        ],
    );
    atlas.locations[0].hidden = true;
    atlas.locations[1].group_id = Some(GroupId::from("grp-hidden"));
    atlas.notes[0].hidden = true;
    atlas.notes[1].group_id = Some(GroupId::from("grp-hidden"));
    atlas.groups.push(hidden_group("grp-hidden"));

    let loc_hidden = LocationId::from("loc-hidden");
    let loc_group_hidden = LocationId::from("loc-group-hidden");

    // Локации: по умолчанию не находятся, с include_hidden=true находятся.
    for (point, id) in [
        ([150.0, 120.0], &loc_hidden),
        ([450.0, 120.0], &loc_group_hidden),
    ] {
        assert_eq!(
            hit_test_location(&atlas, point),
            None,
            "hidden location {id}"
        );
        assert_eq!(
            hit_test_location_with_hidden(&atlas, point, false),
            None,
            "hidden location with include_hidden=false {id}"
        );
        assert_eq!(
            hit_test_location_with_hidden(&atlas, point, true),
            Some(id.clone()),
            "hidden location with include_hidden=true {id}"
        );
        assert_eq!(
            hit_test(&atlas, point, None, None),
            None,
            "full hit-test hides location {id}"
        );
        assert_eq!(
            hit_test_with_labels_note_heights_and_hidden(
                &atlas,
                point,
                None,
                None,
                &[],
                None,
                false
            ),
            None,
            "full hidden-aware hit-test default excludes location {id}"
        );
        assert_eq!(
            hit_test_with_labels_note_heights_and_hidden(
                &atlas,
                point,
                None,
                None,
                &[],
                None,
                true
            ),
            Some(HitTarget::Location {
                location_id: id.clone()
            }),
            "full hidden-aware hit-test includes location {id}"
        );
    }
    assert_eq!(
        hit_test_location(&atlas, [150.0, 420.0]),
        Some(LocationId::from("loc-visible")),
        "visible locations remain hittable"
    );

    // Заметки: скрытые явно и через группу.
    let note_hidden = NoteId::from("note-hidden");
    let note_group_hidden = NoteId::from("note-group-hidden");
    for (point, id) in [
        ([120.0, 310.0], &note_hidden),
        ([420.0, 310.0], &note_group_hidden),
    ] {
        assert_eq!(hit_test_note(&atlas, point), None, "hidden note {id}");
        assert_eq!(
            hit_test_note_with_hidden(&atlas, point, false),
            None,
            "hidden note with include_hidden=false {id}"
        );
        assert_eq!(
            hit_test_note_with_hidden(&atlas, point, true),
            Some(id.clone()),
            "hidden note with include_hidden=true {id}"
        );
        assert_eq!(
            hit_test(&atlas, point, None, None),
            None,
            "full hit-test hides note {id}"
        );
        assert_eq!(
            hit_test_with_labels_note_heights_and_hidden(
                &atlas,
                point,
                None,
                None,
                &[],
                None,
                true
            ),
            Some(HitTarget::Note {
                note_id: id.clone()
            }),
            "full hidden-aware hit-test includes note {id}"
        );
    }

    // Якоря скрытых локаций.
    for (point, anchor_id, location_id) in [
        (
            [200.0, 150.0],
            AnchorId::from("pin-hidden"),
            loc_hidden.clone(),
        ),
        (
            [500.0, 150.0],
            AnchorId::from("pin-group"),
            loc_group_hidden.clone(),
        ),
    ] {
        assert_eq!(
            hit_test_anchor(&atlas, point),
            None,
            "anchor of hidden location {anchor_id}"
        );
        assert_eq!(hit_test_anchor_with_hidden(&atlas, point, false), None);
        assert_eq!(
            hit_test_anchor_with_hidden(&atlas, point, true),
            Some((anchor_id.clone(), location_id.clone())),
            "anchor of hidden location with include_hidden=true {anchor_id}"
        );
    }
    assert_eq!(
        hit_test_anchor(&atlas, [200.0, 450.0]),
        Some((
            AnchorId::from("pin-visible"),
            LocationId::from("loc-visible")
        )),
        "visible anchors remain hittable"
    );

    // Ручки ресайза скрытых локаций.
    for (handle, id) in [
        ([300.0, 200.0], &loc_hidden),
        ([600.0, 200.0], &loc_group_hidden),
    ] {
        assert_eq!(
            hit_test_resize_handle(&atlas, Some(id), handle),
            None,
            "hidden location handle {id}"
        );
        assert_eq!(
            hit_test_resize_handle_with_hidden(&atlas, Some(id), handle, true),
            Some(id.clone()),
            "hidden location handle with include_hidden=true {id}"
        );
        assert_eq!(
            hit_test_with_labels_note_heights_and_hidden(
                &atlas,
                handle,
                Some(id),
                None,
                &[],
                None,
                false
            ),
            None,
            "full hit-test default hides resize handle {id}"
        );
        assert_eq!(
            hit_test_with_labels_note_heights_and_hidden(
                &atlas,
                handle,
                Some(id),
                None,
                &[],
                None,
                true
            ),
            Some(HitTarget::ResizeHandle {
                location_id: id.clone()
            }),
            "full hit-test includes resize handle {id}"
        );
    }
}

#[test]
fn hit_test_excludes_hidden_paths_ends_labels_anchors_and_waypoints_by_default() {
    let mut atlas = project(
        vec![
            location(
                "loc-a",
                0.0,
                0.0,
                100.0,
                1.0,
                vec![anchor("pin-a", 0.5, 0.5)],
            ),
            location(
                "loc-b",
                400.0,
                0.0,
                100.0,
                1.0,
                vec![anchor("pin-b", 0.5, 0.5)],
            ),
            location(
                "loc-d",
                400.0,
                300.0,
                100.0,
                1.0,
                vec![anchor("pin-d", 0.5, 0.5)],
            ),
            location(
                "loc-e",
                0.0,
                300.0,
                100.0,
                1.0,
                vec![anchor("pin-e", 0.5, 0.5)],
            ),
            location(
                "loc-hidden-end",
                200.0,
                250.0,
                100.0,
                1.0,
                vec![anchor("pin-hidden-end", 0.5, 0.5)],
            ),
        ],
        vec![
            {
                let mut hidden_line = shaped_path(
                    "way-hidden-line",
                    "pin-a",
                    "pin-b",
                    PathShape::Angular,
                    PathRouting::Over,
                );
                hidden_line.hidden = true;
                hidden_line
            },
            {
                let mut flex_hidden = shaped_path(
                    "way-flex-hidden",
                    "pin-a",
                    "pin-d",
                    PathShape::Flex,
                    PathRouting::Over,
                );
                flex_hidden.hidden = true;
                flex_hidden
            },
            shaped_path(
                "way-hidden-end",
                "pin-e",
                "pin-hidden-end",
                PathShape::Angular,
                PathRouting::Over,
            ),
        ],
        Vec::new(),
    );
    atlas.locations[4].group_id = Some(GroupId::from("grp-hidden-end"));
    atlas.groups.push(hidden_group("grp-hidden-end"));

    let hidden_line = &atlas.paths[0];
    let line_geometry = path_geometry(&atlas, hidden_line).expect("line geometry");
    let line_midpoint = line_geometry.midpoint();
    assert_eq!(
        hit_test_path(&atlas, line_midpoint, PATH_HIT_TOLERANCE),
        None,
        "explicitly hidden path must not be hit by default"
    );
    assert_eq!(
        hit_test_path_with_hidden(&atlas, line_midpoint, PATH_HIT_TOLERANCE, true),
        Some(hidden_line.id.clone()),
        "explicitly hidden path must be hit with include_hidden=true"
    );
    assert_eq!(
        hit_test(&atlas, line_midpoint, None, None),
        None,
        "full hit-test hides an explicitly hidden path"
    );
    assert_eq!(
        hit_test_with_labels_note_heights_and_hidden(
            &atlas,
            line_midpoint,
            None,
            None,
            &[],
            None,
            true
        ),
        Some(HitTarget::Path {
            path_id: hidden_line.id.clone()
        }),
        "full hit-test includes an explicitly hidden path"
    );

    // Путь со скрытым концом (локация скрыта через группу).
    let hidden_end = &atlas.paths[2];
    let end_geometry = path_geometry(&atlas, hidden_end).expect("hidden-end geometry");
    let end_midpoint = end_geometry.midpoint();
    assert_eq!(
        hit_test_path(&atlas, end_midpoint, PATH_HIT_TOLERANCE),
        None,
        "path with a hidden endpoint must not be hit by default"
    );
    assert_eq!(
        hit_test_path_with_hidden(&atlas, end_midpoint, PATH_HIT_TOLERANCE, true),
        Some(hidden_end.id.clone()),
        "path with a hidden endpoint must be hit with include_hidden=true"
    );
    assert_eq!(hit_test(&atlas, end_midpoint, None, None), None);
    assert_eq!(
        hit_test_with_labels_note_heights_and_hidden(
            &atlas,
            end_midpoint,
            None,
            None,
            &[],
            None,
            true
        ),
        Some(HitTarget::Path {
            path_id: hidden_end.id.clone()
        }),
        "full hit-test includes a path with a hidden endpoint"
    );
    // Якорь скрытой локации-конца.
    let hidden_end_anchor = [250.0, 300.0];
    assert_eq!(hit_test_anchor(&atlas, hidden_end_anchor), None);
    assert_eq!(
        hit_test_anchor_with_hidden(&atlas, hidden_end_anchor, true),
        Some((
            AnchorId::from("pin-hidden-end"),
            LocationId::from("loc-hidden-end")
        ))
    );
    assert_eq!(
        hit_test_with_labels_note_heights_and_hidden(
            &atlas,
            hidden_end_anchor,
            None,
            None,
            &[],
            None,
            true
        ),
        Some(HitTarget::Anchor {
            anchor_id: AnchorId::from("pin-hidden-end"),
            location_id: LocationId::from("loc-hidden-end"),
        })
    );

    // Явная скрытость локации-конца тоже скрывает путь и её якорь.
    let mut explicit_end = atlas.clone();
    explicit_end.locations[4].hidden = true;
    explicit_end.locations[4].group_id = None;
    assert_eq!(
        hit_test_path(&explicit_end, end_midpoint, PATH_HIT_TOLERANCE),
        None
    );
    assert_eq!(
        hit_test_path_with_hidden(&explicit_end, end_midpoint, PATH_HIT_TOLERANCE, true),
        Some(hidden_end.id.clone())
    );
    assert_eq!(hit_test_anchor(&explicit_end, hidden_end_anchor), None);
    assert_eq!(
        hit_test_anchor_with_hidden(&explicit_end, hidden_end_anchor, true),
        Some((
            AnchorId::from("pin-hidden-end"),
            LocationId::from("loc-hidden-end")
        ))
    );

    // Waypoint-маркеры скрытого Flex-пути.
    let flex_hidden = &atlas.paths[1];
    let flex_a = anchor_world_pos_by_id(&atlas, &flex_hidden.from).expect("flex source anchor");
    let flex_b = anchor_world_pos_by_id(&atlas, &flex_hidden.to).expect("flex target anchor");
    let waypoints =
        resolved_waypoint_positions(flex_a, flex_b, PathShape::Flex, &flex_hidden.waypoints);
    assert_eq!(waypoints.len(), 2);
    let waypoint_point = waypoints[0];
    assert_eq!(
        hit_test_waypoint(&atlas, Some(&flex_hidden.id), waypoint_point),
        None,
        "waypoint of hidden path must not be hit by default"
    );
    assert_eq!(
        hit_test_waypoint_with_hidden(&atlas, Some(&flex_hidden.id), waypoint_point, true),
        Some((flex_hidden.id.clone(), 0)),
        "waypoint of hidden path must be hit with include_hidden=true"
    );
    assert_eq!(
        hit_test_with_labels_note_heights_and_hidden(
            &atlas,
            waypoint_point,
            None,
            Some(&flex_hidden.id),
            &[],
            None,
            false
        ),
        None
    );
    assert_eq!(
        hit_test_with_labels_note_heights_and_hidden(
            &atlas,
            waypoint_point,
            None,
            Some(&flex_hidden.id),
            &[],
            None,
            true
        ),
        Some(HitTarget::Waypoint {
            path_id: flex_hidden.id.clone(),
            index: 0,
        })
    );

    // Подписи скрытых путей (собственная скрытость и скрытый конец).
    let make_label = |path_id: &PathId, center: [f32; 2]| PathLabel {
        path_id: path_id.clone(),
        center,
        rect: Rect::from_center(center, [80.0, 28.0]),
        size: [80.0, 28.0],
        overlap_area: 0.0,
    };
    let labels = [
        make_label(&hidden_line.id, [250.0, 90.0]),
        make_label(&hidden_end.id, [120.0, 300.0]),
    ];
    for (point, path_id) in [
        ([250.0, 90.0], &hidden_line.id),
        ([120.0, 300.0], &hidden_end.id),
    ] {
        let label = make_label(path_id, point);
        assert_eq!(
            hit_test_path_labels_in_project(&atlas, std::slice::from_ref(&label), point),
            None,
            "label of hidden path {path_id} must not be hit by default"
        );
        assert_eq!(
            hit_test_path_labels_in_project_with_hidden(
                &atlas,
                std::slice::from_ref(&label),
                point,
                true
            ),
            Some(path_id.clone()),
            "label of hidden path {path_id} must be hit with include_hidden=true"
        );
        assert_eq!(
            hit_test_with_labels(&atlas, point, None, None, &labels),
            None,
            "full hit-test hides label of hidden path {path_id}"
        );
        assert_eq!(
            hit_test_with_labels_note_heights_and_hidden(
                &atlas, point, None, None, &labels, None, true
            ),
            Some(HitTarget::PathLabel {
                path_id: path_id.clone()
            }),
            "full hit-test includes label of hidden path {path_id}"
        );
    }

    // Ручка ресайза скрытой локации (скрытый конец пути).
    let hidden_end_id = LocationId::from("loc-hidden-end");
    let handle = [300.0, 350.0];
    assert_eq!(
        hit_test_resize_handle(&atlas, Some(&hidden_end_id), handle),
        None
    );
    assert_eq!(
        hit_test_resize_handle_with_hidden(&atlas, Some(&hidden_end_id), handle, true),
        Some(hidden_end_id.clone())
    );
    assert_eq!(
        hit_test_with_labels_note_heights_and_hidden(
            &atlas,
            handle,
            Some(&hidden_end_id),
            None,
            &[],
            None,
            false
        ),
        None
    );
    assert_eq!(
        hit_test_with_labels_note_heights_and_hidden(
            &atlas,
            handle,
            Some(&hidden_end_id),
            None,
            &[],
            None,
            true
        ),
        Some(HitTarget::ResizeHandle {
            location_id: hidden_end_id
        })
    );
}

#[test]
fn hit_test_include_hidden_participates_in_normal_z_priority() {
    let mut atlas = project(
        vec![location("loc-hidden", 0.0, 0.0, 200.0, 2.0, Vec::new())],
        Vec::new(),
        vec![note("note-visible", 0.0, 0.0, "Видимая заметка", 0)],
    );
    atlas.locations[0].hidden = true;
    atlas.locations[0].z_index = 10;
    let point = [20.0, 20.0];

    assert_eq!(
        hit_test(&atlas, point, None, None),
        Some(HitTarget::Note {
            note_id: NoteId::from("note-visible")
        }),
        "hidden higher-z location is ignored by default, visible note wins"
    );
    assert_eq!(
        hit_test_with_labels_note_heights_and_hidden(&atlas, point, None, None, &[], None, false),
        Some(HitTarget::Note {
            note_id: NoteId::from("note-visible")
        })
    );
    assert_eq!(
        hit_test_with_labels_note_heights_and_hidden(&atlas, point, None, None, &[], None, true),
        Some(HitTarget::Location {
            location_id: LocationId::from("loc-hidden")
        }),
        "with include_hidden=true the hidden location participates normally and wins by z_index"
    );
}

// ---------------------------------------------------------------------------
// QA: размер якорей в hit-test, цели заметок и линия-указатель
// ---------------------------------------------------------------------------

#[test]
fn anchor_hit_radius_and_hit_test_anchor_respect_anchor_size() {
    let base_anchor = anchor("pin-a", 0.5, 0.5);
    assert_eq!(ANCHOR_HIT_RADIUS, 14.0);
    assert_eq!(anchor_hit_radius(&base_anchor), 14.0, "size=None → 14");
    for (size, expected) in [
        (MIN_ANCHOR_SIZE, 14.0),
        (10.0, 14.0),
        (10.5, 14.5),
        (16.0, 20.0),
        (32.0, 36.0),
        (MAX_ANCHOR_SIZE, 36.0),
    ] {
        let mut sized = base_anchor.clone();
        sized.size = Some(size);
        assert_close(
            anchor_hit_radius(&sized),
            expected,
            EPS,
            &format!("anchor_hit_radius(size={size})"),
        );
    }

    let project_with_size = |size: Option<f32>| {
        let mut location = location(
            "loc-a",
            100.0,
            100.0,
            200.0,
            2.0,
            vec![anchor("pin-a", 0.5, 0.5)],
        );
        location.anchors[0].size = size;
        project(vec![location], Vec::new(), Vec::new())
    };
    let pin = AnchorId::from("pin-a");
    let loc_id = LocationId::from("loc-a");
    let expected_hit = Some((pin.clone(), loc_id.clone()));
    let center = [200.0, 150.0];

    // size=None: радиус 14 px, граница включительно.
    let default_sized = project_with_size(None);
    assert_eq!(anchor_world_pos_by_id(&default_sized, &pin), Some(center));
    assert_eq!(
        hit_test_anchor(&default_sized, [200.0, 164.0]),
        expected_hit
    );
    assert_eq!(hit_test_anchor(&default_sized, [200.0, 164.01]), None);
    assert_eq!(
        hit_test_anchor(&default_sized, [214.0, 150.0]),
        expected_hit
    );
    assert_eq!(hit_test_anchor(&default_sized, [214.01, 150.0]), None);

    // size=10: max(14, 10+4) = 14 — поведение не меняется.
    let size_10 = project_with_size(Some(10.0));
    assert_eq!(anchor_hit_radius(&size_10.locations[0].anchors[0]), 14.0);
    assert_eq!(hit_test_anchor(&size_10, [200.0, 164.0]), expected_hit);
    assert_eq!(hit_test_anchor(&size_10, [200.0, 164.01]), None);

    // size=16: радиус 20 px.
    let size_16 = project_with_size(Some(16.0));
    assert_eq!(anchor_hit_radius(&size_16.locations[0].anchors[0]), 20.0);
    assert_eq!(hit_test_anchor(&size_16, [200.0, 170.0]), expected_hit);
    assert_eq!(hit_test_anchor(&size_16, [200.0, 170.01]), None);
    assert_eq!(hit_test_anchor(&size_16, [179.0, 150.0]), None);

    // size=32: радиус 36 px, увеличенный маркер ловится и по диагонали.
    let size_32 = project_with_size(Some(32.0));
    assert_eq!(anchor_hit_radius(&size_32.locations[0].anchors[0]), 36.0);
    assert_eq!(hit_test_anchor(&size_32, [200.0, 186.0]), expected_hit);
    assert_eq!(hit_test_anchor(&size_32, [200.0, 186.01]), None);
    let diagonal_25 = [200.0 + 15.0, 150.0 + 20.0];
    assert!(dist(diagonal_25, center) < 36.0);
    assert_eq!(hit_test_anchor(&size_32, diagonal_25), expected_hit);
    assert_eq!(
        hit_test(&size_32, [200.0, 180.0], None, None),
        Some(HitTarget::Anchor {
            anchor_id: pin.clone(),
            location_id: loc_id.clone(),
        }),
        "full hit-test uses the sized anchor radius"
    );

    // Скрытый увеличенный якорь исключается по умолчанию и находится с include_hidden=true.
    let mut hidden_sized = size_32.clone();
    hidden_sized.locations[0].hidden = true;
    let point_30 = [200.0, 180.0];
    assert_eq!(hit_test_anchor(&hidden_sized, point_30), None);
    assert_eq!(
        hit_test_anchor_with_hidden(&hidden_sized, point_30, false),
        None
    );
    assert_eq!(
        hit_test_anchor_with_hidden(&hidden_sized, point_30, true),
        expected_hit
    );
    assert_eq!(
        hit_test_with_labels_note_heights_and_hidden(
            &hidden_sized,
            point_30,
            None,
            None,
            &[],
            None,
            false
        ),
        None
    );
    assert_eq!(
        hit_test_with_labels_note_heights_and_hidden(
            &hidden_sized,
            point_30,
            None,
            None,
            &[],
            None,
            true
        ),
        Some(HitTarget::Anchor {
            anchor_id: pin.clone(),
            location_id: loc_id.clone(),
        })
    );
    let mut hidden_default = default_sized.clone();
    hidden_default.locations[0].hidden = true;
    assert_eq!(
        hit_test_anchor_with_hidden(&hidden_default, point_30, true),
        None,
        "30 px away misses a hidden default-sized anchor"
    );
}

#[test]
fn note_link_target_point_resolves_every_target_kind_and_missing_targets() {
    let mut atlas = project(
        vec![
            location(
                "loc-a",
                100.0,
                100.0,
                200.0,
                2.0,
                vec![anchor("pin-a", 0.5, 0.5)],
            ),
            location(
                "loc-b",
                500.0,
                100.0,
                200.0,
                2.0,
                vec![anchor("pin-b", 0.25, 0.75)],
            ),
        ],
        vec![path("way-ab", "pin-a", "pin-b")],
        vec![
            note("note-in-root", 700.0, 400.0, "в корне", 0),
            note("note-in-child", 40.0, 500.0, "в дочерней", 0),
            note("note-unrelated", 900.0, 900.0, "вне групп", 0),
        ],
    );
    atlas.locations[0].group_id = Some(GroupId::from("grp-child"));
    atlas.locations[1].group_id = Some(GroupId::from("grp-root"));
    atlas.notes[0].group_id = Some(GroupId::from("grp-root"));
    atlas.notes[1].group_id = Some(GroupId::from("grp-child"));
    atlas.groups = vec![
        Group {
            id: GroupId::from("grp-root"),
            name: "Корень".to_owned(),
            color: GroupColor::Gold,
            parent_id: None,
            hidden: false,
            locked: false,
        },
        Group {
            id: GroupId::from("grp-child"),
            name: "Дочерняя".to_owned(),
            color: GroupColor::Mint,
            parent_id: Some(GroupId::from("grp-root")),
            hidden: false,
            locked: false,
        },
        Group {
            id: GroupId::from("grp-empty"),
            name: "Пустая".to_owned(),
            color: GroupColor::Slate,
            parent_id: None,
            hidden: false,
            locked: false,
        },
    ];

    let target_note = |attachment: Option<NoteAttachment>| {
        let mut target = note("note-target", 10.0, 20.0, "цель", 0);
        target.attachment = attachment;
        target
    };

    assert_eq!(
        note_link_target_point(&atlas, &target_note(None)),
        None,
        "unattached note has no link target"
    );

    let loc_a = &atlas.locations[0];
    let expected_location = Some(location_card_rect(loc_a).center());
    assert_eq!(
        note_link_target_point(
            &atlas,
            &target_note(Some(NoteAttachment::Location {
                location_id: loc_a.id.clone(),
                u: 0.25,
                v: 0.75,
            }))
        ),
        expected_location,
        "location target is the center of the location card"
    );

    let pin_b = AnchorId::from("pin-b");
    let expected_anchor = anchor_world_pos_by_id(&atlas, &pin_b);
    assert_eq!(expected_anchor, Some([550.0, 175.0]));
    assert_eq!(
        note_link_target_point(
            &atlas,
            &target_note(Some(NoteAttachment::Anchor {
                anchor_id: pin_b.clone(),
                offset_x: 40.0,
                offset_y: -30.0,
            }))
        ),
        expected_anchor,
        "anchor target is the anchor world position (offset does not change the point)"
    );

    let way_ab = PathId::from("way-ab");
    let path_geometry = path_geometry(&atlas, &atlas.paths[0]).expect("path anchors exist");
    let expected_path = Some(path_geometry.midpoint());
    assert_eq!(
        note_link_target_point(
            &atlas,
            &target_note(Some(NoteAttachment::Path {
                path_id: way_ab.clone(),
            }))
        ),
        expected_path,
        "path target is the path geometry midpoint"
    );

    let root_bounds = [
        location_card_rect(&atlas.locations[0]),
        location_card_rect(&atlas.locations[1]),
        note_rect(&atlas.notes[0]),
        note_rect(&atlas.notes[1]),
    ]
    .into_iter()
    .reduce(|current, rect| current.union(&rect))
    .expect("root group has members");
    let expected_root = Some(root_bounds.center());
    assert_eq!(
        note_link_target_point(
            &atlas,
            &target_note(Some(NoteAttachment::Group {
                group_id: GroupId::from("grp-root"),
            }))
        ),
        expected_root,
        "group target is the center of the union bounds of the whole subtree"
    );

    let child_bounds = [
        location_card_rect(&atlas.locations[0]),
        note_rect(&atlas.notes[1]),
    ]
    .into_iter()
    .reduce(|current, rect| current.union(&rect))
    .expect("child group has members");
    let expected_child = Some(child_bounds.center());
    assert_eq!(
        note_link_target_point(
            &atlas,
            &target_note(Some(NoteAttachment::Group {
                group_id: GroupId::from("grp-child"),
            }))
        ),
        expected_child,
        "child group target only includes its own subtree"
    );
    assert_ne!(expected_root, expected_child);

    for attachment in [
        NoteAttachment::Location {
            location_id: LocationId::from("loc-missing"),
            u: 0.5,
            v: 0.5,
        },
        NoteAttachment::Anchor {
            anchor_id: AnchorId::from("pin-missing"),
            offset_x: 0.0,
            offset_y: 0.0,
        },
        NoteAttachment::Path {
            path_id: PathId::from("way-missing"),
        },
        NoteAttachment::Group {
            group_id: GroupId::from("grp-missing"),
        },
        NoteAttachment::Group {
            group_id: GroupId::from("grp-empty"),
        },
    ] {
        assert_eq!(
            note_link_target_point(&atlas, &target_note(Some(attachment.clone()))),
            None,
            "missing or empty target {attachment:?} has no link point"
        );
    }
}

#[test]
fn note_leader_line_returns_closest_boundary_point_and_rejects_invalid_inputs() {
    let rect = Rect::new(100.0, 50.0, 80.0, 40.0);
    assert_eq!((rect.right(), rect.bottom()), (180.0, 90.0));

    // Внутри и на границе/углах линия не рисуется.
    for point in [
        [140.0, 70.0],
        [100.0, 50.0],
        [180.0, 50.0],
        [180.0, 90.0],
        [100.0, 90.0],
        [140.0, 50.0],
        [180.0, 70.0],
        [140.0, 90.0],
        [100.0, 70.0],
    ] {
        assert_eq!(
            note_leader_line(rect, point),
            None,
            "point {point:?} inside/on the note rect needs no leader"
        );
    }

    // Снаружи: start — ближайшая точка границы, цель сохраняется.
    for (target, expected_start) in [
        ([200.0, 70.0], [180.0, 70.0]),
        ([0.0, 70.0], [100.0, 70.0]),
        ([140.0, 0.0], [140.0, 50.0]),
        ([140.0, 150.0], [140.0, 90.0]),
        ([300.0, 300.0], [180.0, 90.0]),
        ([-50.0, -50.0], [100.0, 50.0]),
        ([300.0, 50.0], [180.0, 50.0]),
        ([100.0, -100.0], [100.0, 50.0]),
        ([350.0, 70.0], [180.0, 70.0]),
    ] {
        assert_eq!(
            note_leader_line(rect, target),
            Some((expected_start, target)),
            "leader for target {target:?}"
        );
        assert!(
            rect.contains(expected_start),
            "start {expected_start:?} must lie on the note rect boundary"
        );
    }

    // Вырожденные и неконечные прямоугольники — None.
    for bad_rect in [
        Rect::new(0.0, 0.0, 0.0, 10.0),
        Rect::new(0.0, 0.0, 10.0, 0.0),
        Rect::new(0.0, 0.0, -10.0, 10.0),
        Rect::new(0.0, 0.0, 10.0, -10.0),
        Rect::new(f32::NAN, 0.0, 10.0, 10.0),
        Rect::new(0.0, f32::INFINITY, 10.0, 10.0),
        Rect::new(0.0, 0.0, f32::NAN, 10.0),
        Rect::new(0.0, 0.0, 10.0, f32::NEG_INFINITY),
    ] {
        assert_eq!(
            note_leader_line(bad_rect, [200.0, 70.0]),
            None,
            "degenerate/non-finite rect {bad_rect:?} yields no leader"
        );
    }
    for bad_target in [
        [f32::NAN, 70.0],
        [200.0, f32::INFINITY],
        [f32::NEG_INFINITY, 0.0],
        [200.0, f32::NAN],
    ] {
        assert_eq!(
            note_leader_line(rect, bad_target),
            None,
            "non-finite target {bad_target:?} yields no leader"
        );
    }
}
