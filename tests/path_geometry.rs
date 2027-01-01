//! Интеграционные тесты геометрии путей (Task 4): обход чужих карточек,
//! fallback, наконечник, hit-test и производительность на 60 локациях.

use std::time::{Duration, Instant};

use gridmap_helper::geometry::*;
use gridmap_helper::model::*;

mod support;

use support::*;

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn clearance_rect(location: &Location) -> Rect {
    location_frame_rect(location).inflate(ROUTE_CLEARANCE)
}

fn strictly_inside(rect: &Rect, point: [f32; 2]) -> bool {
    let inset = 1.0e-3;
    point[0] > rect.x + inset
        && point[0] < rect.right() - inset
        && point[1] > rect.y + inset
        && point[1] < rect.bottom() - inset
}

/// Сэмплирует итоговую геометрию с шагом 2 px и проверяет, что она не заходит
/// внутрь расширенных прямоугольников `image + FRAME_PAD + ROUTE_CLEARANCE`.
fn assert_outside_obstacles(geometry: &PathGeometry, obstacles: &[&Location]) {
    let samples = geometry.sample(2.0);
    assert!(
        samples.len() >= 2,
        "geometry must produce at least two samples"
    );
    for point in &samples {
        for obstacle in obstacles {
            let rect = clearance_rect(obstacle);
            assert!(
                !strictly_inside(&rect, *point),
                "sample {point:?} enters clearance rectangle {rect:?} of {}",
                obstacle.id
            );
        }
    }
    for pair in samples.windows(2) {
        assert!(
            dist(pair[0], pair[1]) <= 2.0 + EPS,
            "sample spacing must not exceed 2 px"
        );
    }
}

fn location_index_for_anchor(project: &Project, anchor_id: &AnchorId) -> Option<usize> {
    project
        .locations
        .iter()
        .position(|candidate| candidate.anchors.iter().any(|pin| &pin.id == anchor_id))
}

/// Источник и цель — карточки по краям; третья карточка перекрывает хорду.
fn corridor_project() -> Project {
    project(
        "Обход",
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
                280.0,
                0.0,
                160.0,
                1.6,
                vec![anchor("pin-block", 0.5, 0.5)],
            ),
        ],
        Vec::new(),
        Vec::new(),
    )
}

/// Три чужие карточки, ступенчато перекрывающие хорду между источником и целью.
fn multi_obstacle_project() -> Project {
    project(
        "Лабиринт",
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
                1120.0,
                0.0,
                160.0,
                1.6,
                vec![anchor("pin-target", 0.0, 0.5)],
            ),
            location(
                "loc-block-1",
                240.0,
                -10.0,
                160.0,
                1.6,
                vec![anchor("pin-block-1", 0.5, 0.5)],
            ),
            location(
                "loc-block-2",
                580.0,
                60.0,
                160.0,
                1.6,
                vec![anchor("pin-block-2", 0.5, 0.5)],
            ),
            location(
                "loc-block-3",
                900.0,
                -40.0,
                160.0,
                1.6,
                vec![anchor("pin-block-3", 0.5, 0.5)],
            ),
        ],
        Vec::new(),
        Vec::new(),
    )
}

/// Сетка 10×6 из 60 локаций: 4 длинных Around-пути через ряды и 14 коротких Over-путей.
fn grid_project() -> Project {
    let mut locations = Vec::with_capacity(60);
    for row in 0..6 {
        for col in 0..10 {
            let id = format!("loc-{row}-{col}");
            let x = col as f32 * 300.0;
            let y = row as f32 * 240.0;
            locations.push(location(
                &id,
                x,
                y,
                160.0,
                1.6,
                vec![
                    anchor(&format!("pin-{row}-{col}-out"), 1.0, 0.5),
                    anchor(&format!("pin-{row}-{col}-in"), 0.0, 0.5),
                ],
            ));
        }
    }
    let shapes = [PathShape::Curved, PathShape::Flex, PathShape::Angular];
    let mut paths = Vec::with_capacity(18);
    for row in 0..4 {
        let mut way = path(
            &format!("way-row-{row}"),
            &format!("pin-{row}-0-out"),
            &format!("pin-{row}-9-in"),
            24.0,
        );
        way.shape = shapes[row % shapes.len()];
        way.routing = PathRouting::Around;
        paths.push(way);
    }
    for index in 0..14 {
        let row = index % 6;
        let from_col = (index * 3) % 8;
        let to_col = from_col + 1;
        let mut way = path(
            &format!("way-short-{index}"),
            &format!("pin-{row}-{from_col}-out"),
            &format!("pin-{row}-{to_col}-in"),
            12.0,
        );
        way.shape = shapes[index % shapes.len()];
        paths.push(way);
    }
    Project {
        title: "Сетка".to_owned(),
        locations,
        paths,
        notes: Vec::new(),
        groups: Vec::new(),
    }
}

#[test]
fn around_single_foreign_card_for_every_shape() {
    let project = corridor_project();
    let obstacle = &project.locations[2];
    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        let mut way = path("way-around", "pin-source", "pin-target", 24.0);
        way.shape = shape;
        way.routing = PathRouting::Around;
        way.bend = 0.4;
        way.waypoints = default_flex_waypoints();
        let geometry = path_geometry(&project, &way).expect("source and target anchors exist");

        assert_eq!(geometry.start, [160.0, 50.0]);
        assert_eq!(geometry.target, [520.0, 50.0]);
        assert_eq!(geometry.shape, shape);
        assert_eq!(
            geometry.routing,
            PathRouting::Around,
            "{shape:?} must detour around the card on the chord"
        );
        assert_outside_obstacles(&geometry, &[obstacle]);
        assert_close(
            dist(geometry.tip, geometry.target),
            ARROW_GAP,
            1.0e-2,
            "tip stays ARROW_GAP before target",
        );
        assert_eq!(geometry.end(), geometry.tip);

        let deviation = geometry
            .flatten(0.25)
            .iter()
            .map(|point| (point[1] - 50.0).abs())
            .fold(0.0f32, f32::max);
        assert!(
            deviation > 60.0,
            "{shape:?} must leave the straight chord, deviation {deviation}"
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
fn around_multiple_foreign_cards_is_deterministic_and_order_independent() {
    let project = multi_obstacle_project();
    let obstacles = [
        &project.locations[2],
        &project.locations[3],
        &project.locations[4],
    ];
    let mut reordered = project.clone();
    reordered.locations = vec![
        project.locations[0].clone(),
        project.locations[1].clone(),
        project.locations[4].clone(),
        project.locations[2].clone(),
        project.locations[3].clone(),
    ];

    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        let mut way = path("way-multi", "pin-source", "pin-target", 24.0);
        way.shape = shape;
        way.routing = PathRouting::Around;
        let geometry = path_geometry(&project, &way).expect("anchors exist");
        let again = path_geometry(&project, &way).expect("anchors exist");
        let permuted = path_geometry(&reordered, &way).expect("anchors exist");

        assert_eq!(
            geometry.routing,
            PathRouting::Around,
            "{shape:?} must route around all three cards"
        );
        assert_eq!(geometry, again, "route must be deterministic ({shape:?})");
        assert_eq!(
            geometry, permuted,
            "obstacle order must not change the route ({shape:?})"
        );
        assert_outside_obstacles(&geometry, &obstacles);
        assert_close(
            dist(geometry.tip, [1120.0, 50.0]),
            ARROW_GAP,
            1.0e-2,
            "tip stays ARROW_GAP before target",
        );
        let deviation = geometry
            .flatten(0.25)
            .iter()
            .map(|point| (point[1] - 50.0).abs())
            .fold(0.0f32, f32::max);
        assert!(
            deviation > 60.0,
            "{shape:?} must detour around the staggered cards, deviation {deviation}"
        );
    }
}

#[test]
fn notes_are_not_obstacles_and_blocked_anchor_falls_back_to_over() {
    let mut with_note = corridor_project();
    with_note.notes.push(Note {
        id: NoteId::from("note-chord"),
        x: 300.0,
        y: -20.0,
        width: NOTE_DEFAULT_WIDTH,
        height: None,
        tone: NoteTone::Parchment,
        title: "Заметка на пути".to_owned(),
        text: "Не препятствие для обхода.".to_owned(),
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
        attachment: None,
    });
    let plain = corridor_project();
    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        let mut way = path("way-around", "pin-source", "pin-target", 24.0);
        way.shape = shape;
        way.routing = PathRouting::Around;
        let without_note = path_geometry(&plain, &way).expect("anchors exist");
        let with_note_geometry = path_geometry(&with_note, &way).expect("anchors exist");
        assert_eq!(with_note_geometry.routing, PathRouting::Around);
        assert_eq!(
            with_note_geometry, without_note,
            "notes must not change the Around route ({shape:?})"
        );
        assert_outside_obstacles(&with_note_geometry, &[&with_note.locations[2]]);
    }

    // Только источник и цель (и заметка на хорде): чужих локаций нет → прямая форма Over.
    let mut no_obstacles = corridor_project();
    no_obstacles.locations.truncate(2);
    no_obstacles.notes = with_note.notes.clone();
    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        let mut around = path("way-around", "pin-source", "pin-target", 24.0);
        around.shape = shape;
        around.routing = PathRouting::Around;
        around.bend = 0.25;
        let mut over = around.clone();
        over.routing = PathRouting::Over;
        let around_geometry = path_geometry(&no_obstacles, &around).expect("anchors exist");
        let over_geometry = path_geometry(&no_obstacles, &over).expect("anchors exist");
        assert_eq!(
            around_geometry.routing,
            PathRouting::Over,
            "a note alone must not trigger Around ({shape:?})"
        );
        assert_eq!(
            around_geometry, over_geometry,
            "no foreign locations → Over geometry ({shape:?})"
        );
    }

    // Чужая карточка накрывает якорь-источник запасом ROUTE_CLEARANCE → обход невозможен → Over.
    let blocked_project = project(
        "Закрытый якорь",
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
                170.0,
                20.0,
                80.0,
                1.0,
                vec![anchor("pin-block", 0.5, 0.5)],
            ),
        ],
        Vec::new(),
        Vec::new(),
    );
    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        let mut around = path("way-around", "pin-source", "pin-target", 24.0);
        around.shape = shape;
        around.routing = PathRouting::Around;
        around.bend = 0.2;
        let mut over = around.clone();
        over.routing = PathRouting::Over;
        let around_geometry = path_geometry(&blocked_project, &around).expect("anchors exist");
        let over_geometry = path_geometry(&blocked_project, &over).expect("anchors exist");
        assert_eq!(
            around_geometry.routing,
            PathRouting::Over,
            "blocked anchor falls back to Over ({shape:?})"
        );
        assert_eq!(
            around_geometry, over_geometry,
            "fallback equals the Over geometry ({shape:?})"
        );
    }
}

#[test]
fn around_ignores_bend_and_waypoints_and_tip_stays_fourteen_pixels_from_target() {
    let project = corridor_project();
    let obstacle = &project.locations[2];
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
        let mut plain = path("way-around", "pin-source", "pin-target", 24.0);
        plain.shape = shape;
        plain.routing = PathRouting::Around;
        let mut extras = plain.clone();
        extras.bend = 0.55;
        extras.waypoints = waypoints.to_vec();
        let plain_geometry = path_geometry(&project, &plain).expect("anchors exist");
        let extras_geometry = path_geometry(&project, &extras).expect("anchors exist");
        assert_eq!(plain_geometry.routing, PathRouting::Around);
        assert_eq!(extras_geometry.routing, PathRouting::Around);
        assert_eq!(
            plain_geometry, extras_geometry,
            "Around must ignore bend/waypoints ({shape:?})"
        );
        assert_outside_obstacles(&extras_geometry, &[obstacle]);

        let mut over = plain.clone();
        over.routing = PathRouting::Over;
        let over_geometry = path_geometry(&project, &over).expect("anchors exist");
        assert_eq!(over_geometry.routing, PathRouting::Over);
        for (name, geometry) in [("around", &extras_geometry), ("over", &over_geometry)] {
            let target = geometry.target;
            assert_close(
                dist(geometry.tip, target),
                ARROW_GAP,
                1.0e-2,
                "tip is ARROW_GAP before target",
            );
            assert_eq!(geometry.end(), geometry.tip, "{name} end equals tip");
            let dir_len = geometry.dir[0].hypot(geometry.dir[1]);
            assert_close(dir_len, 1.0, 1.0e-2, "arrow direction is a unit vector");
            assert_eq!(geometry.arrow_core()[0], geometry.tip);
            assert_eq!(geometry.arrow_casing()[0], geometry.tip);
        }
    }
}

#[test]
fn around_short_chord_keeps_fourteen_pixel_tip_gap_for_all_shapes() {
    // F-01: якоря на расстоянии 12 px (< ARROW_GAP = 14), но чужое препятствие
    // в стороне включает режим Around. Кончик обязан быть ровно в 14 px от цели.
    let atlas = project(
        "Короткая хорда",
        vec![
            location(
                "loc-source",
                0.0,
                0.0,
                12.0,
                1.0,
                vec![anchor("pin-source", 1.0, 0.5)],
            ),
            location(
                "loc-target",
                24.0,
                0.0,
                12.0,
                1.0,
                vec![anchor("pin-target", 0.0, 0.5)],
            ),
            location(
                "loc-far",
                200.0,
                200.0,
                60.0,
                1.0,
                vec![anchor("pin-far", 0.5, 0.5)],
            ),
        ],
        Vec::new(),
        Vec::new(),
    );
    let a = [12.0, 6.0];
    let b = [24.0, 6.0];
    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        let mut way = path("way-short", "pin-source", "pin-target", 24.0);
        way.shape = shape;
        way.routing = PathRouting::Around;
        let geometry = path_geometry(&atlas, &way).expect("anchors exist");
        assert_eq!(geometry.start, a);
        assert_eq!(geometry.target, b);
        assert_close(
            dist(geometry.tip, geometry.target),
            ARROW_GAP,
            EPS,
            "tip is exactly ARROW_GAP from target on a short chord",
        );
        assert_eq!(geometry.end(), geometry.tip, "{shape:?} ends at tip");
        if geometry.routing == PathRouting::Over {
            let mut over = way.clone();
            over.routing = PathRouting::Over;
            let expected = path_geometry(&atlas, &over).expect("Over geometry exists");
            assert_eq!(
                geometry, expected,
                "short-chord fallback equals Over geometry ({shape:?})"
            );
        } else {
            assert_eq!(geometry.routing, PathRouting::Around);
        }
    }
}

#[test]
fn hit_test_path_finds_each_shape_and_respects_tolerance() {
    let mut project = corridor_project();
    let way_id = PathId::from("way-around");
    for shape in [PathShape::Curved, PathShape::Flex, PathShape::Angular] {
        for routing in [PathRouting::Over, PathRouting::Around] {
            let mut way = path("way-around", "pin-source", "pin-target", 24.0);
            way.shape = shape;
            way.routing = routing;
            let geometry = path_geometry(&project, &way).expect("anchors exist");
            project.paths = vec![way];
            assert_eq!(
                hit_test_path(&project, geometry.midpoint(), PATH_HIT_TOLERANCE),
                Some(way_id.clone()),
                "midpoint of {shape:?}/{routing:?} must hit its path"
            );
            assert_eq!(
                hit_test_path(&project, [0.0, 0.0], PATH_HIT_TOLERANCE),
                None,
                "far point must not hit {shape:?}/{routing:?}"
            );
        }
    }

    // Прямой Angular-путь из [160, 50] в кончик [506, 50]: допуск PATH_HIT_TOLERANCE = 10 px.
    let mut straight = path("way-around", "pin-source", "pin-target", 24.0);
    straight.shape = PathShape::Angular;
    project.paths = vec![straight];
    assert_eq!(
        hit_test_path(&project, [333.0, 59.5], PATH_HIT_TOLERANCE),
        Some(way_id.clone()),
        "9.5 px off the line is a hit"
    );
    assert_eq!(
        hit_test_path(&project, [333.0, 60.5], PATH_HIT_TOLERANCE),
        None,
        "10.5 px off the line is outside the 10 px tolerance"
    );
}

#[test]
fn geometry_on_sixty_locations_completes_quickly_and_stays_consistent() {
    let project = grid_project();
    assert_eq!(project.locations.len(), 60);
    assert_eq!(project.paths.len(), 18);
    let started = Instant::now();
    let mut around_routes = 0usize;
    let mut over_routes = 0usize;
    for way in &project.paths {
        let geometry = path_geometry(&project, way).expect("all grid anchors exist");
        if way.routing == PathRouting::Around {
            assert_eq!(
                geometry.routing,
                PathRouting::Around,
                "row path {} must find a detour",
                way.id
            );
            around_routes += 1;
            let source =
                location_index_for_anchor(&project, &way.from).expect("source owner exists");
            let target = location_index_for_anchor(&project, &way.to).expect("target owner exists");
            let obstacles: Vec<&Location> = project
                .locations
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != source && *index != target)
                .map(|(_, candidate)| candidate)
                .collect();
            assert_eq!(obstacles.len(), 58);
            assert_outside_obstacles(&geometry, &obstacles);
        } else {
            assert_eq!(geometry.routing, PathRouting::Over);
            over_routes += 1;
        }
        assert_close(
            dist(geometry.tip, geometry.target),
            ARROW_GAP,
            1.0e-2,
            "tip stays ARROW_GAP before target",
        );
    }
    assert_eq!(around_routes, 4);
    assert_eq!(over_routes, 14);

    let probe = &project.paths[9];
    let probe_geometry = path_geometry(&project, probe).expect("probe geometry exists");
    assert_eq!(
        hit_test_path(&project, probe_geometry.midpoint(), PATH_HIT_TOLERANCE),
        Some(probe.id.clone()),
        "hit-test finds a short Over path in the grid"
    );
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(5),
        "geometry on 60 locations took {elapsed:?}"
    );
}
