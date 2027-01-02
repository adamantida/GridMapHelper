//! Интеграционные тесты маршрутов (Task 7): сквозные сценарии на `Project`,
//! альтернативы, матрица и производительность на 150 локациях / 400 путях.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use gridmap_helper::model::*;
use gridmap_helper::routes::*;

mod support;

use support::*;

fn loc(id: &str) -> LocationId {
    LocationId::from(id)
}

fn node(id: &str) -> RouteNodeId {
    RouteNodeId::Location(loc(id))
}

fn anchor_node(id: &str) -> RouteNodeId {
    RouteNodeId::Anchor(AnchorId::from(id))
}

fn way(id: &str) -> PathId {
    PathId::from(id)
}

/// Демо-подобный атлас: 3 локации, 3 пути, 6 якорей.
fn demo_project() -> Project {
    project(
        "Земли Семи Ветров",
        vec![
            location(
                "loc-pass",
                0.0,
                0.0,
                160.0,
                1.6,
                vec![
                    anchor("pin-pass-north", 0.8, 0.2),
                    anchor("pin-pass-south", 0.2, 0.8),
                ],
            ),
            location(
                "loc-harbor",
                300.0,
                0.0,
                160.0,
                1.6,
                vec![
                    anchor("pin-harbor-market", 0.8, 0.3),
                    anchor("pin-harbor-dock", 0.2, 0.8),
                ],
            ),
            location(
                "loc-observatory",
                150.0,
                260.0,
                160.0,
                1.6,
                vec![
                    anchor("pin-observatory-gate", 0.5, 0.1),
                    anchor("pin-observatory-steps", 0.5, 0.9),
                ],
            ),
        ],
        vec![
            path("way-salt", "pin-pass-north", "pin-harbor-market", 72.0),
            path(
                "way-contraband",
                "pin-pass-south",
                "pin-observatory-gate",
                48.0,
            ),
            path(
                "way-forgotten",
                "pin-harbor-dock",
                "pin-observatory-steps",
                8.0,
            ),
        ],
        Vec::new(),
    )
}

fn chain_weight(index: usize) -> f32 {
    1.0 + 0.25 * (index % 3) as f32
}

fn chain_cost(from: usize, to: usize) -> f32 {
    (from..to).map(chain_weight).sum()
}

/// 150 локаций и 400 путей: цепочка `loc-000 → … → loc-149` с весами 1.0/1.25/1.5
/// и 251 более тяжёлый «короткий» путь, не улучшающий матрицу.
fn large_project() -> Project {
    let mut locations = Vec::with_capacity(150);
    for index in 0..150 {
        locations.push(location(
            &format!("loc-{index:03}"),
            index as f32 * 400.0,
            0.0,
            160.0,
            1.6,
            vec![anchor(&format!("pin-{index:03}"), 0.5, 0.5)],
        ));
    }
    let mut paths = Vec::with_capacity(400);
    for index in 0..149 {
        let next = index + 1;
        paths.push(path(
            &format!("way-chain-{index:03}"),
            &format!("pin-{index:03}"),
            &format!("pin-{next:03}"),
            chain_weight(index),
        ));
    }
    let mut extras = 0usize;
    'steps: for step in [2usize, 3, 5, 10, 15, 25, 50, 100] {
        for from in 0..(150 - step) {
            if extras == 251 {
                break 'steps;
            }
            let to = from + step;
            paths.push(path(
                &format!("way-short-{extras:03}"),
                &format!("pin-{from:03}"),
                &format!("pin-{to:03}"),
                chain_cost(from, to) + 5.0,
            ));
            extras += 1;
        }
    }
    assert_eq!(paths.len(), 400);
    Project {
        title: "Большой граф".to_owned(),
        locations,
        paths,
        notes: Vec::new(),
        groups: Vec::new(),
    }
}

#[test]
fn demo_project_alternatives_and_matrix_end_to_end() {
    let project = demo_project();
    assert_eq!(project.locations.len(), 3);
    assert_eq!(project.paths.len(), 3);
    let anchor_count: usize = project
        .locations
        .iter()
        .map(|location| location.anchors.len())
        .sum();
    assert_eq!(anchor_count, 6);

    let graph = RouteGraph::from_project(&project);
    assert_eq!(
        graph.nodes,
        vec![
            node("loc-pass"),
            node("loc-harbor"),
            node("loc-observatory")
        ]
    );
    assert_eq!(graph.edges.len(), 3);

    let routes = alternative_routes(&graph, &node("loc-pass"), &node("loc-observatory"))
        .expect("demo graph must have routes");
    assert_eq!(routes.len(), 2);
    assert_eq!(routes[0].path_ids(), vec![way("way-contraband")]);
    assert_close(routes[0].total_hours, 48.0, EPS, "direct contraband trail");
    assert_eq!(routes[0].from, node("loc-pass"));
    assert_eq!(routes[0].to, node("loc-observatory"));
    assert_eq!(
        routes[0].legs,
        vec![RouteLeg {
            path_id: way("way-contraband"),
            from: node("loc-pass"),
            to: node("loc-observatory"),
            from_location: loc("loc-pass"),
            to_location: loc("loc-observatory"),
            hours: 48.0,
        }]
    );
    assert_eq!(
        routes[1].path_ids(),
        vec![way("way-salt"), way("way-forgotten")]
    );
    assert_close(
        routes[1].total_hours,
        80.0,
        EPS,
        "salt road 72 + forgotten trail 8",
    );
    assert_eq!(routes[1].legs.len(), 2);
    assert_eq!(
        routes[1].legs[0],
        RouteLeg {
            path_id: way("way-salt"),
            from: node("loc-pass"),
            to: node("loc-harbor"),
            from_location: loc("loc-pass"),
            to_location: loc("loc-harbor"),
            hours: 72.0,
        }
    );
    assert_eq!(
        routes[1].legs[1],
        RouteLeg {
            path_id: way("way-forgotten"),
            from: node("loc-harbor"),
            to: node("loc-observatory"),
            from_location: loc("loc-harbor"),
            to_location: loc("loc-observatory"),
            hours: 8.0,
        }
    );
    assert_close(
        routes[1].legs.iter().map(|leg| leg.hours).sum::<f32>(),
        routes[1].total_hours,
        EPS,
        "total equals the sum of legs",
    );

    let shortest = shortest_route(&graph, &node("loc-pass"), &node("loc-observatory"))
        .expect("shortest route exists");
    assert_eq!(shortest, routes[0]);

    let matrix = CostMatrix::from_project(&project);
    assert_eq!(matrix.size(), 3);
    assert_eq!(matrix.costs.len(), 3);
    assert!(matrix.costs.iter().all(|row| row.len() == 3));
    assert_eq!(
        matrix.cost(&node("loc-pass"), &node("loc-observatory")),
        Some(48.0),
        "direct 48 beats salt+forgotten 80"
    );
    assert_eq!(
        matrix.cost(&node("loc-pass"), &node("loc-harbor")),
        Some(72.0)
    );
    assert_eq!(
        matrix.cost(&node("loc-harbor"), &node("loc-observatory")),
        Some(8.0),
        "north harbor → observatory = 8"
    );
    assert_eq!(
        matrix.cost(&node("loc-observatory"), &node("loc-harbor")),
        None,
        "reverse direction has no roads"
    );
    assert_eq!(
        matrix.cost(&node("loc-observatory"), &node("loc-pass")),
        None
    );
    assert_eq!(matrix.cost(&node("loc-harbor"), &node("loc-pass")), None);
    assert_eq!(matrix.cost(&node("loc-pass"), &node("loc-pass")), Some(0.0));
    assert_eq!(matrix.cost_at(0, 2), Some(48.0));
    assert_eq!(matrix.cost_at(2, 1), None);
    assert_eq!(matrix.cost_at(3, 0), None);
    assert_eq!(matrix.index_of(&node("loc-observatory")), Some(2));
    assert_eq!(matrix.index_of(&node("loc-missing")), None);
    assert_eq!(matrix.cost(&node("loc-missing"), &node("loc-pass")), None);
    assert_eq!(CostMatrix::from_graph(&graph), matrix);
    assert_eq!(floyd_warshall(&graph), matrix);
    assert_eq!(matrix.costs[0][2], Some(48.0));
}

#[test]
fn parallel_edges_loops_and_unreachable_locations_end_to_end() {
    let project = project(
        "Параллельные и петли",
        vec![
            location(
                "loc-a",
                0.0,
                0.0,
                100.0,
                1.0,
                vec![anchor("pin-a", 0.5, 0.5), anchor("pin-a-2", 0.2, 0.8)],
            ),
            location(
                "loc-b",
                200.0,
                0.0,
                100.0,
                1.0,
                vec![anchor("pin-b", 0.5, 0.5)],
            ),
            location(
                "loc-isolated",
                400.0,
                0.0,
                100.0,
                1.0,
                vec![anchor("pin-isolated", 0.5, 0.5)],
            ),
        ],
        vec![
            path("way-b-slow", "pin-a", "pin-b", 30.0),
            path("way-b-fast", "pin-a", "pin-b", 12.0),
            path("way-loop", "pin-a", "pin-a-2", 1.0),
            path("way-ghost", "pin-a", "pin-missing", 2.0),
        ],
        Vec::new(),
    );
    let graph = RouteGraph::from_project(&project);
    assert_eq!(graph.nodes.len(), 3);
    assert_eq!(graph.edges.len(), 2, "loop and unknown anchor are ignored");

    let routes = alternative_routes(&graph, &node("loc-a"), &node("loc-b"))
        .expect("two parallel routes exist");
    assert_eq!(routes.len(), 2);
    assert_eq!(routes[0].path_ids(), vec![way("way-b-fast")]);
    assert_eq!(routes[1].path_ids(), vec![way("way-b-slow")]);
    assert_eq!(routes[0].total_hours, 12.0);
    assert_eq!(routes[1].total_hours, 30.0);
    assert_eq!(
        shortest_route(&graph, &node("loc-a"), &node("loc-b"))
            .expect("shortest route exists")
            .path_ids(),
        vec![way("way-b-fast")]
    );
    let sequences: HashSet<Vec<PathId>> = routes.iter().map(Route::path_ids).collect();
    assert_eq!(
        sequences.len(),
        routes.len(),
        "route sequences must be unique"
    );

    let matrix = CostMatrix::from_project(&project);
    assert_eq!(matrix.size(), 3);
    assert_eq!(
        matrix.cost(&node("loc-a"), &node("loc-b")),
        Some(12.0),
        "parallel edges contribute the minimum"
    );
    assert_eq!(
        matrix.cost(&node("loc-b"), &node("loc-a")),
        None,
        "direction is respected"
    );
    assert_eq!(
        matrix.cost(&node("loc-a"), &node("loc-a")),
        Some(0.0),
        "loop does not change the zero diagonal"
    );
    assert_eq!(matrix.cost(&node("loc-isolated"), &node("loc-a")), None);
    assert_eq!(matrix.cost(&node("loc-a"), &node("loc-isolated")), None);
    assert!(
        alternative_routes(&graph, &node("loc-a"), &node("loc-isolated"))
            .expect("unreachable pair is not an error")
            .is_empty()
    );
    assert!(shortest_route(&graph, &node("loc-a"), &node("loc-isolated")).is_none());
    assert_eq!(matrix.index_of(&node("loc-isolated")), Some(2));
}

#[test]
fn large_graph_routes_and_matrix_are_fast_and_correct() {
    let project = large_project();
    assert_eq!(project.locations.len(), 150);
    assert_eq!(project.paths.len(), 400);
    assert_close(chain_cost(0, 149), 186.0, EPS, "chain cost sanity check");
    let expected_short = chain_cost(0, 6);

    let started = Instant::now();
    let graph = RouteGraph::from_project(&project);
    assert_eq!(graph.nodes.len(), 150);
    assert_eq!(graph.edges.len(), 400);

    let routes =
        alternative_routes(&graph, &node("loc-000"), &node("loc-006")).expect("short routes exist");
    assert_eq!(routes.len(), MAX_ROUTE_ALTERNATIVES);
    assert_close(
        routes[0].total_hours,
        expected_short,
        EPS,
        "first route is the six-edge chain",
    );
    let expected_first_ids: Vec<PathId> = (0..6)
        .map(|index| PathId::from(format!("way-chain-{index:03}")))
        .collect();
    assert_eq!(routes[0].path_ids(), expected_first_ids);
    let mut sequences = HashSet::new();
    let mut previous_total = 0.0f32;
    for route in &routes {
        assert!(
            route.total_hours >= previous_total - EPS,
            "routes are sorted by non-decreasing cost"
        );
        previous_total = route.total_hours;
        assert!(
            route.total_hours >= expected_short - EPS,
            "heavier shortcuts never beat the chain"
        );
        assert_eq!(route.from, node("loc-000"));
        assert_eq!(route.to, node("loc-006"));
        assert_eq!(route.legs.len(), route.path_ids().len());
        for pair in route.legs.windows(2) {
            assert_eq!(
                pair[0].to_location, pair[1].from_location,
                "legs form a contiguous path"
            );
        }
        assert_eq!(route.legs[0].from_location, loc("loc-000"));
        assert_eq!(route.legs[route.legs.len() - 1].to_location, loc("loc-006"));
        assert_close(
            route.legs.iter().map(|leg| leg.hours).sum::<f32>(),
            route.total_hours,
            EPS,
            "total equals the sum of legs",
        );
        assert!(
            sequences.insert(route.path_ids()),
            "route sequences must be unique"
        );
    }
    assert_eq!(sequences.len(), routes.len());

    let long = shortest_route(&graph, &node("loc-000"), &node("loc-149"))
        .expect("the full chain is reachable");
    assert_close(
        long.total_hours,
        chain_cost(0, 149),
        EPS,
        "shortest 0 → 149 follows the whole chain",
    );
    assert_eq!(long.legs.len(), 149);
    assert_eq!(long.legs[0].path_id, way("way-chain-000"));
    assert_eq!(long.legs[148].path_id, way("way-chain-148"));

    // F-04: полный прогон Йена на длинной цепочке 0 → 149 (5 альтернатив).
    let long_started = Instant::now();
    let long_alternatives = alternative_routes(&graph, &node("loc-000"), &node("loc-149"))
        .expect("long alternatives exist");
    let long_elapsed = long_started.elapsed();
    assert_eq!(long_alternatives.len(), MAX_ROUTE_ALTERNATIVES);
    assert_close(
        long_alternatives[0].total_hours,
        chain_cost(0, 149),
        EPS,
        "first long alternative is the full chain",
    );
    assert_eq!(long_alternatives[0].legs.len(), 149);
    assert_eq!(
        long_alternatives[0].path_ids(),
        (0..149)
            .map(|index| PathId::from(format!("way-chain-{index:03}")))
            .collect::<Vec<_>>()
    );
    let mut long_sequences = HashSet::new();
    let mut previous_long_total = 0.0f32;
    for route in &long_alternatives {
        assert_eq!(route.from, node("loc-000"));
        assert_eq!(route.to, node("loc-149"));
        assert!(
            route.total_hours >= previous_long_total - EPS,
            "long alternatives are sorted by non-decreasing cost"
        );
        previous_long_total = route.total_hours;
        assert!(
            route.total_hours >= chain_cost(0, 149) - EPS,
            "heavier shortcuts never beat the chain"
        );
        for pair in route.legs.windows(2) {
            assert_eq!(
                pair[0].to_location, pair[1].from_location,
                "long legs form a contiguous path"
            );
        }
        assert_eq!(route.legs[0].from_location, loc("loc-000"));
        assert_eq!(route.legs[route.legs.len() - 1].to_location, loc("loc-149"));
        assert_close(
            route.legs.iter().map(|leg| leg.hours).sum::<f32>(),
            route.total_hours,
            EPS,
            "long route total equals the sum of legs",
        );
        assert!(
            long_sequences.insert(route.path_ids()),
            "long route sequences must be unique"
        );
    }
    assert_eq!(long_sequences.len(), long_alternatives.len());
    assert!(
        long_elapsed < Duration::from_secs(5),
        "alternative_routes 0 → 149 on 150 locations / 400 paths took {long_elapsed:?}"
    );

    let matrix = CostMatrix::from_project(&project);
    assert_eq!(matrix.size(), 150);
    for (from, to) in [
        (0usize, 1usize),
        (0, 149),
        (1, 4),
        (10, 20),
        (75, 149),
        (149, 149),
    ] {
        let actual = matrix
            .cost(
                &node(&format!("loc-{from:03}")),
                &node(&format!("loc-{to:03}")),
            )
            .expect("forward pair is reachable");
        assert_close(
            actual,
            chain_cost(from, to),
            EPS,
            "matrix forward cost follows the chain",
        );
    }
    for (from, to) in [(1usize, 0usize), (149, 0), (75, 74), (149, 148)] {
        assert_eq!(
            matrix.cost(
                &node(&format!("loc-{from:03}")),
                &node(&format!("loc-{to:03}"))
            ),
            None,
            "no reverse edges exist"
        );
    }
    assert_eq!(matrix.cost(&node("loc-000"), &node("loc-000")), Some(0.0));
    assert_close(
        matrix
            .cost(&node("loc-000"), &node("loc-149"))
            .expect("0 → 149 is reachable"),
        chain_cost(0, 149),
        EPS,
        "matrix agrees with the long route total",
    );

    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(5),
        "150 locations / 400 paths took {elapsed:?}"
    );
}

#[test]
fn parallel_paths_and_visible_project_filtering_work_end_to_end() {
    let mut bidi = path("way-bidi", "pin-a", "pin-b", 12.0);
    bidi.bidirectional = true;
    let atlas = project(
        "Параллельные и скрытые",
        vec![
            location(
                "loc-a",
                0.0,
                0.0,
                100.0,
                1.0,
                vec![anchor("pin-a", 0.3, 0.3), anchor("pin-a2", 0.7, 0.7)],
            ),
            location(
                "loc-b",
                200.0,
                0.0,
                100.0,
                1.0,
                vec![anchor("pin-b", 0.3, 0.3), anchor("pin-b2", 0.7, 0.7)],
            ),
        ],
        vec![
            path("way-fast", "pin-a", "pin-b", 5.0),
            path("way-alt-anchor", "pin-a2", "pin-b2", 8.0),
            bidi,
            path("way-slow", "pin-a", "pin-b", 30.0),
        ],
        Vec::new(),
    );

    let graph = RouteGraph::from_project(&atlas);
    assert_eq!(graph.edges.len(), 5, "four parallel + one reverse edge");
    let routes = alternative_routes(&graph, &node("loc-a"), &node("loc-b")).expect("routes exist");
    assert_eq!(
        routes
            .iter()
            .map(|route| (route.path_ids(), route.total_hours))
            .collect::<Vec<_>>(),
        vec![
            (vec![way("way-fast")], 5.0),
            (vec![way("way-alt-anchor")], 8.0),
            (vec![way("way-bidi")], 12.0),
            (vec![way("way-slow")], 30.0),
        ]
    );
    assert_eq!(
        shortest_route(&graph, &node("loc-a"), &node("loc-b"))
            .expect("shortest exists")
            .path_ids(),
        vec![way("way-fast")]
    );
    let matrix = CostMatrix::from_project(&atlas);
    assert_eq!(matrix.cost(&node("loc-a"), &node("loc-b")), Some(5.0));
    assert_eq!(
        matrix.cost(&node("loc-b"), &node("loc-a")),
        Some(12.0),
        "reverse edge comes from the bidirectional parallel path"
    );

    // Скрытый путь быстрее видимого, но калькулятор/матрица получают visible_project.
    let mut hidden = path("way-hidden", "pin-a", "pin-b", 0.5);
    hidden.hidden = true;
    let mut with_hidden = atlas.clone();
    with_hidden.paths.push(hidden);
    assert_eq!(
        CostMatrix::from_project(&with_hidden).cost(&node("loc-a"), &node("loc-b")),
        Some(0.5),
        "unfiltered graph would use the hidden path"
    );
    let visible = visible_project(&with_hidden);
    assert!(
        visible
            .paths
            .iter()
            .all(|path| path.id != way("way-hidden"))
    );
    let visible_graph = RouteGraph::from_project(&visible);
    assert_eq!(
        alternative_routes(&visible_graph, &node("loc-a"), &node("loc-b"))
            .expect("visible routes exist")[0]
            .path_ids(),
        vec![way("way-fast")]
    );
    assert_eq!(
        CostMatrix::from_project(&visible).cost(&node("loc-a"), &node("loc-b")),
        Some(5.0)
    );
}

#[test]
fn point_graph_same_location_parallel_bidirectional_and_visible_filtering_end_to_end() {
    let mut bidi = path("way-bidi", "pin-b", "pin-c", 7.0);
    bidi.bidirectional = true;
    let atlas = project(
        "Точечные маршруты",
        vec![
            location(
                "loc-a",
                0.0,
                0.0,
                100.0,
                1.0,
                vec![anchor("pin-a1", 0.2, 0.2), anchor("pin-a2", 0.8, 0.8)],
            ),
            location(
                "loc-b",
                200.0,
                0.0,
                100.0,
                1.0,
                vec![anchor("pin-b", 0.5, 0.5)],
            ),
            location(
                "loc-c",
                400.0,
                0.0,
                100.0,
                1.0,
                vec![anchor("pin-c", 0.5, 0.5)],
            ),
        ],
        vec![
            path("way-same", "pin-a1", "pin-a2", 3.0),
            path("way-b", "pin-a1", "pin-b", 5.0),
            path("way-b-slow", "pin-a1", "pin-b", 20.0),
            path("way-a2-b", "pin-a2", "pin-b", 4.0),
            bidi,
            path("way-loop", "pin-a1", "pin-a1", 1.0),
            path("way-ghost", "pin-a1", "pin-missing", 2.0),
            path("way-zero", "pin-a1", "pin-b", 0.0),
        ],
        Vec::new(),
    );
    let graph = RouteGraph::from_project_points(&atlas);
    let a1 = anchor_node("pin-a1");
    let a2 = anchor_node("pin-a2");
    let b = anchor_node("pin-b");
    let c = anchor_node("pin-c");
    assert_eq!(
        graph.nodes,
        vec![a1.clone(), a2.clone(), b.clone(), c.clone()]
    );
    let edge_ids: Vec<PathId> = graph
        .edges
        .iter()
        .map(|edge| edge.path_id.clone())
        .collect();
    assert_eq!(
        edge_ids,
        vec![
            way("way-same"),
            way("way-b"),
            way("way-b-slow"),
            way("way-a2-b"),
            way("way-bidi"),
            way("way-bidi"),
        ],
        "same-location path, parallel edges and bidirectional pair are kept; loop/ghost/zero skipped"
    );
    assert_eq!(graph.edges[0].from, a1);
    assert_eq!(graph.edges[0].to, a2);
    assert_eq!(graph.edges[0].from_location, loc("loc-a"));
    assert_eq!(graph.edges[0].to_location, loc("loc-a"));
    assert_eq!(graph.edges[4].from, b);
    assert_eq!(graph.edges[4].to, c);
    assert_eq!(graph.edges[5].from, c);
    assert_eq!(graph.edges[5].to, b);

    let routes = alternative_routes(&graph, &a1, &b).expect("point routes exist");
    assert_eq!(
        routes
            .iter()
            .map(|route| (route.path_ids(), route.total_hours))
            .collect::<Vec<_>>(),
        vec![
            (vec![way("way-b")], 5.0),
            (vec![way("way-same"), way("way-a2-b")], 7.0),
            (vec![way("way-b-slow")], 20.0),
        ]
    );
    assert_eq!(
        routes[0].legs,
        vec![RouteLeg {
            path_id: way("way-b"),
            from: a1.clone(),
            to: b.clone(),
            from_location: loc("loc-a"),
            to_location: loc("loc-b"),
            hours: 5.0,
        }]
    );
    assert_eq!(
        shortest_route(&graph, &a1, &b)
            .expect("shortest point route exists")
            .path_ids(),
        vec![way("way-b")]
    );
    let backward = alternative_routes(&graph, &c, &b).expect("reverse point route exists");
    assert_eq!(backward.len(), 1);
    assert_eq!(backward[0].path_ids(), vec![way("way-bidi")]);

    let points = CostMatrix::from_project_points(&atlas);
    assert_eq!(
        points.nodes,
        vec![a1.clone(), a2.clone(), b.clone(), c.clone()]
    );
    for node in &points.nodes {
        assert_eq!(points.cost(node, node), Some(0.0));
    }
    assert_eq!(points.cost(&a1, &a2), Some(3.0));
    assert_eq!(points.cost(&a1, &b), Some(5.0));
    assert_eq!(points.cost(&a1, &c), Some(12.0), "a1→b 5 + b→c 7 = 12");
    assert_eq!(points.cost(&b, &c), Some(7.0));
    assert_eq!(points.cost(&c, &b), Some(7.0), "bidirectional reverse edge");
    assert_eq!(points.cost(&c, &a1), None);
    assert_eq!(points.cost(&b, &a1), None);
    assert_eq!(points.index_of(&a2), Some(1));
    assert_eq!(points.index_of(&node("loc-a")), None);

    let locations = CostMatrix::from_project(&atlas);
    assert_eq!(
        locations.nodes,
        vec![node("loc-a"), node("loc-b"), node("loc-c")]
    );
    assert_eq!(
        locations.cost(&node("loc-a"), &node("loc-b")),
        Some(4.0),
        "location matrix takes the minimum across paths through different anchors"
    );
    assert_eq!(
        locations.cost(&node("loc-a"), &node("loc-c")),
        Some(11.0),
        "loc-a→loc-b 4 + loc-b→loc-c 7 = 11"
    );
    assert_eq!(locations.cost(&node("loc-b"), &node("loc-c")), Some(7.0));
    assert_eq!(locations.cost(&node("loc-c"), &node("loc-b")), Some(7.0));
    assert_eq!(locations.cost(&node("loc-b"), &node("loc-a")), None);
    assert_eq!(locations.cost(&node("loc-c"), &node("loc-a")), None);

    // Скрытый путь быстрее видимых, но в граф/матрицу попадает только после visible_project.
    let mut hidden = path("way-hidden-point", "pin-a1", "pin-a2", 0.1);
    hidden.hidden = true;
    let mut with_hidden = atlas.clone();
    with_hidden.paths.push(hidden);
    assert_eq!(
        CostMatrix::from_project_points(&with_hidden).cost(&a1, &a2),
        Some(0.1),
        "unfiltered point graph would use the hidden path"
    );
    let visible = visible_project(&with_hidden);
    assert!(
        visible
            .paths
            .iter()
            .all(|path| path.id != way("way-hidden-point"))
    );
    let visible_graph = RouteGraph::from_project_points(&visible);
    assert_eq!(visible_graph.nodes, graph.nodes);
    assert_eq!(visible_graph.edges.len(), graph.edges.len());
    assert_eq!(
        CostMatrix::from_project_points(&visible).cost(&a1, &a2),
        Some(3.0)
    );
    assert_eq!(
        shortest_route(&visible_graph, &a1, &a2)
            .expect("visible shortest point route")
            .path_ids(),
        vec![way("way-same")]
    );
}
