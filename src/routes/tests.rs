//! Модульные тесты маршрутов (Task 7): граф локаций, альтернативы и матрица.

use std::collections::HashSet;

use crate::model::*;
use crate::routes::*;

const EPS: f32 = 1.0e-3;

fn assert_close(actual: f32, expected: f32, eps: f32, context: &str) {
    assert!(
        (actual - expected).abs() <= eps,
        "{context}: expected {expected}, got {actual} (tolerance {eps})"
    );
}

fn anchor(id: &str, u: f32, v: f32) -> Anchor {
    Anchor {
        id: AnchorId::from(id),
        name: id.to_owned(),
        u,
        v,
    }
}

fn location(id: &str, anchors: Vec<Anchor>) -> Location {
    Location {
        id: LocationId::from(id),
        title: id.to_owned(),
        description: String::new(),
        image: AssetId::from(format!("asset-{id}")),
        x: 0.0,
        y: 0.0,
        width: 100.0,
        aspect: 1.0,
        anchors,
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
        hidden: false,
        locked: false,
    }
}

fn path(id: &str, from: &str, to: &str, hours: f32) -> Path {
    Path {
        id: PathId::from(id),
        from: AnchorId::from(from),
        to: AnchorId::from(to),
        name: id.to_owned(),
        duration: String::new(),
        travel_hours: hours,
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

fn project(title: &str, locations: Vec<Location>, paths: Vec<Path>) -> Project {
    Project {
        title: title.to_owned(),
        locations,
        paths,
        notes: Vec::new(),
        groups: Vec::new(),
    }
}

fn loc(id: &str) -> LocationId {
    LocationId::from(id)
}

fn way(id: &str) -> PathId {
    PathId::from(id)
}

fn demo_project() -> Project {
    project(
        "Земли Семи Ветров",
        vec![
            location(
                "loc-pass",
                vec![
                    anchor("pin-pass-north", 0.84, 0.3),
                    anchor("pin-pass-south", 0.3, 0.8),
                ],
            ),
            location(
                "loc-harbor",
                vec![
                    anchor("pin-harbor-market", 0.5, 0.5),
                    anchor("pin-harbor-dock", 0.2, 0.8),
                ],
            ),
            location(
                "loc-observatory",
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
    )
}

#[test]
fn bidirectional_path_adds_reverse_edge_routes_and_matrix_both_ways() {
    let mut bidi = path("way-bidi", "pin-a", "pin-b", 12.0);
    bidi.bidirectional = true;
    let project = project(
        "Двунаправленная стрелка",
        vec![
            location("loc-a", vec![anchor("pin-a", 0.5, 0.5)]),
            location("loc-b", vec![anchor("pin-b", 0.5, 0.5)]),
            location("loc-c", vec![anchor("pin-c", 0.5, 0.5)]),
        ],
        vec![bidi, path("way-bc", "pin-b", "pin-c", 3.0)],
    );
    let graph = RouteGraph::from_project(&project);
    assert_eq!(graph.edges.len(), 3, "direct + reverse + one-way edge");
    let reverse = graph
        .outgoing_edges(&loc("loc-b"))
        .into_iter()
        .find(|edge| edge.to == loc("loc-a"))
        .expect("reverse edge from bidирекционный path");
    assert_eq!(reverse.path_id, way("way-bidi"));
    assert_close(reverse.hours, 12.0, EPS, "reverse edge hours");

    let forward = shortest_route(&graph, &loc("loc-a"), &loc("loc-b")).expect("A -> B");
    let backward = shortest_route(&graph, &loc("loc-b"), &loc("loc-a")).expect("B -> A");
    assert_close(forward.total_hours, 12.0, EPS, "forward route");
    assert_close(backward.total_hours, 12.0, EPS, "backward route");
    assert_eq!(backward.path_ids(), vec![way("way-bidi")]);
    let via_c = shortest_route(&graph, &loc("loc-b"), &loc("loc-c")).expect("B -> C");
    assert_close(via_c.total_hours, 3.0, EPS, "one-way edge unchanged");

    let matrix = CostMatrix::from_project(&project);
    assert_close(
        matrix
            .cost(&loc("loc-a"), &loc("loc-b"))
            .expect("A->B cost"),
        12.0,
        EPS,
        "A -> B matrix",
    );
    assert_close(
        matrix
            .cost(&loc("loc-b"), &loc("loc-a"))
            .expect("B->A cost"),
        12.0,
        EPS,
        "B -> A matrix",
    );
    assert!(matrix.cost(&loc("loc-c"), &loc("loc-b")).is_none());
}

#[test]
fn route_graph_from_project_builds_vertices_and_edges() {
    let project = demo_project();
    let graph = RouteGraph::from_project(&project);

    assert_eq!(
        graph.locations,
        vec![loc("loc-pass"), loc("loc-harbor"), loc("loc-observatory")]
    );
    assert_eq!(graph.edges.len(), 3);
    assert_eq!(
        graph.edges[0],
        RouteEdge {
            path_id: way("way-salt"),
            from: loc("loc-pass"),
            to: loc("loc-harbor"),
            hours: 72.0,
        }
    );
    assert_eq!(
        graph.edges[1],
        RouteEdge {
            path_id: way("way-contraband"),
            from: loc("loc-pass"),
            to: loc("loc-observatory"),
            hours: 48.0,
        }
    );
    assert_eq!(
        graph.edges[2],
        RouteEdge {
            path_id: way("way-forgotten"),
            from: loc("loc-harbor"),
            to: loc("loc-observatory"),
            hours: 8.0,
        }
    );
    assert_eq!(graph.location_index(&loc("loc-pass")), Some(0));
    assert_eq!(graph.location_index(&loc("loc-harbor")), Some(1));
    assert_eq!(graph.location_index(&loc("loc-observatory")), Some(2));
    assert_eq!(graph.location_index(&loc("loc-missing")), None);

    let pass_outgoing: Vec<PathId> = graph
        .outgoing_edges(&loc("loc-pass"))
        .into_iter()
        .map(|edge| edge.path_id.clone())
        .collect();
    assert_eq!(
        pass_outgoing,
        vec![way("way-salt"), way("way-contraband")],
        "outgoing edges keep project path order"
    );
    let harbor_outgoing: Vec<PathId> = graph
        .outgoing_edges(&loc("loc-harbor"))
        .into_iter()
        .map(|edge| edge.path_id.clone())
        .collect();
    assert_eq!(harbor_outgoing, vec![way("way-forgotten")]);
    assert!(graph.outgoing_edges(&loc("loc-observatory")).is_empty());
    assert!(graph.outgoing_edges(&loc("loc-missing")).is_empty());
    assert_eq!(graph, RouteGraph::from_project(&project));
}

#[test]
fn route_graph_keeps_parallel_edges_and_skips_invalid_paths() {
    let locations = vec![
        location(
            "loc-a",
            vec![anchor("pin-a", 0.5, 0.5), anchor("pin-a-2", 0.2, 0.8)],
        ),
        location("loc-b", vec![anchor("pin-b", 0.5, 0.5)]),
        location("loc-c", vec![anchor("pin-c", 0.5, 0.5)]),
    ];
    let paths = vec![
        path("way-par-1", "pin-a", "pin-b", 10.0),
        path("way-par-2", "pin-a", "pin-b", 15.0),
        path("way-loop-same-anchor", "pin-a", "pin-a", 5.0),
        path("way-loop-two-anchors", "pin-a", "pin-a-2", 5.0),
        path("way-missing-from", "pin-ghost", "pin-b", 7.0),
        path("way-missing-to", "pin-a", "pin-ghost", 7.0),
        path("way-zero", "pin-a", "pin-c", 0.0),
        path("way-negative", "pin-a", "pin-c", -3.0),
        path("way-nan", "pin-a", "pin-c", f32::NAN),
        path("way-infinite", "pin-a", "pin-c", f32::INFINITY),
        path("way-b-c", "pin-b", "pin-c", 4.0),
    ];
    let project = project("Некорректные рёбра", locations, paths);
    let graph = RouteGraph::from_project(&project);

    assert_eq!(graph.locations.len(), 3);
    let edge_ids: Vec<PathId> = graph
        .edges
        .iter()
        .map(|edge| edge.path_id.clone())
        .collect();
    assert_eq!(
        edge_ids,
        vec![way("way-par-1"), way("way-par-2"), way("way-b-c")],
        "parallel edges are kept; loops, unknown anchors and invalid hours are skipped"
    );
    assert_eq!(graph.edges[0].hours, 10.0);
    assert_eq!(graph.edges[1].hours, 15.0);
    assert_eq!(graph.edges[2].from, loc("loc-b"));
    assert_eq!(graph.edges[2].to, loc("loc-c"));
    let outgoing_a: Vec<PathId> = graph
        .outgoing_edges(&loc("loc-a"))
        .into_iter()
        .map(|edge| edge.path_id.clone())
        .collect();
    assert_eq!(outgoing_a, vec![way("way-par-1"), way("way-par-2")]);
    assert!(graph.outgoing_edges(&loc("loc-c")).is_empty());
}

#[test]
fn demo_graph_alternative_routes_return_48_and_80_hours() {
    let graph = RouteGraph::from_project(&demo_project());
    let routes = alternative_routes(&graph, &loc("loc-pass"), &loc("loc-observatory"))
        .expect("demo graph has routes");
    assert_eq!(routes.len(), 2);

    let direct = &routes[0];
    assert_eq!(direct.from, loc("loc-pass"));
    assert_eq!(direct.to, loc("loc-observatory"));
    assert_close(direct.total_hours, 48.0, EPS, "direct route total");
    assert_eq!(
        direct.legs,
        vec![RouteLeg {
            path_id: way("way-contraband"),
            from_location: loc("loc-pass"),
            to_location: loc("loc-observatory"),
            hours: 48.0,
        }]
    );
    assert_eq!(direct.path_ids(), vec![way("way-contraband")]);

    let detour = &routes[1];
    assert_close(detour.total_hours, 80.0, EPS, "salt + forgotten total");
    assert_eq!(detour.from, loc("loc-pass"));
    assert_eq!(detour.to, loc("loc-observatory"));
    assert_eq!(detour.legs.len(), 2);
    assert_eq!(
        detour.legs[0],
        RouteLeg {
            path_id: way("way-salt"),
            from_location: loc("loc-pass"),
            to_location: loc("loc-harbor"),
            hours: 72.0,
        }
    );
    assert_eq!(
        detour.legs[1],
        RouteLeg {
            path_id: way("way-forgotten"),
            from_location: loc("loc-harbor"),
            to_location: loc("loc-observatory"),
            hours: 8.0,
        }
    );
    assert_eq!(
        detour.path_ids(),
        vec![way("way-salt"), way("way-forgotten")]
    );
    assert_close(
        detour.legs.iter().map(|leg| leg.hours).sum::<f32>(),
        detour.total_hours,
        EPS,
        "total equals the sum of legs",
    );

    let shortest = shortest_route(&graph, &loc("loc-pass"), &loc("loc-observatory"))
        .expect("shortest route exists");
    assert_eq!(shortest, *direct);
    assert_eq!(
        k_shortest_routes(&graph, &loc("loc-pass"), &loc("loc-observatory"), 1)
            .expect("k = 1 is allowed"),
        vec![direct.clone()]
    );
    assert_eq!(
        k_shortest_routes(&graph, &loc("loc-pass"), &loc("loc-observatory"), 5)
            .expect("k = 5 is allowed"),
        routes
    );
    let harbor_to_observatory = shortest_route(&graph, &loc("loc-harbor"), &loc("loc-observatory"))
        .expect("harbor → observatory exists");
    assert_eq!(harbor_to_observatory.total_hours, 8.0);
    assert_eq!(harbor_to_observatory.path_ids(), vec![way("way-forgotten")]);
    assert!(shortest_route(&graph, &loc("loc-observatory"), &loc("loc-harbor")).is_none());
    assert!(shortest_route(&graph, &loc("loc-pass"), &loc("loc-pass")).is_none());
    assert!(shortest_route(&graph, &loc("loc-pass"), &loc("loc-missing")).is_none());
    assert!(shortest_route(&graph, &loc("loc-missing"), &loc("loc-pass")).is_none());
}

#[test]
fn k_shortest_routes_handles_limits_identity_and_unknown_locations() {
    let graph = RouteGraph::from_project(&demo_project());
    let pass = loc("loc-pass");
    let observatory = loc("loc-observatory");
    let too_many = MAX_ROUTE_ALTERNATIVES + 1;

    assert_eq!(
        k_shortest_routes(&graph, &pass, &observatory, 0),
        Ok(Vec::new())
    );
    assert_eq!(k_shortest_routes(&graph, &pass, &pass, 3), Ok(Vec::new()));
    assert_eq!(
        k_shortest_routes(&graph, &pass, &observatory, too_many),
        Err(RouteError::TooManyAlternatives {
            requested: too_many,
            max: MAX_ROUTE_ALTERNATIVES,
        })
    );
    assert_eq!(
        k_shortest_routes(&graph, &pass, &pass, too_many),
        Err(RouteError::TooManyAlternatives {
            requested: too_many,
            max: MAX_ROUTE_ALTERNATIVES,
        })
    );
    assert_eq!(
        k_shortest_routes(&graph, &pass, &observatory, MAX_ROUTE_ALTERNATIVES)
            .expect("k = MAX_ROUTE_ALTERNATIVES is allowed")
            .len(),
        2
    );
    assert_eq!(
        k_shortest_routes(&graph, &loc("loc-missing"), &observatory, 1),
        Err(RouteError::UnknownSource(loc("loc-missing")))
    );
    assert_eq!(
        k_shortest_routes(&graph, &pass, &loc("loc-missing"), 1),
        Err(RouteError::UnknownTarget(loc("loc-missing")))
    );
    assert_eq!(
        k_shortest_routes(&graph, &loc("loc-missing"), &observatory, 0),
        Err(RouteError::UnknownSource(loc("loc-missing"))),
        "unknown locations are reported before the k == 0 short-circuit"
    );
    assert_eq!(
        alternative_routes(&graph, &pass, &observatory).expect("alternatives"),
        k_shortest_routes(&graph, &pass, &observatory, MAX_ROUTE_ALTERNATIVES).expect("k = max")
    );
}

#[test]
fn unreachable_locations_and_empty_graph_are_handled() {
    let project = project(
        "Пусто",
        vec![
            location("loc-a", vec![anchor("pin-a", 0.5, 0.5)]),
            location("loc-b", vec![anchor("pin-b", 0.5, 0.5)]),
        ],
        Vec::new(),
    );
    let graph = RouteGraph::from_project(&project);
    assert_eq!(graph.locations.len(), 2);
    assert!(graph.edges.is_empty());
    assert_eq!(
        k_shortest_routes(&graph, &loc("loc-a"), &loc("loc-b"), 5),
        Ok(Vec::new())
    );
    assert!(shortest_route(&graph, &loc("loc-a"), &loc("loc-b")).is_none());
    assert!(
        alternative_routes(&graph, &loc("loc-a"), &loc("loc-b"))
            .expect("unreachable pair is not an error")
            .is_empty()
    );
    let matrix = CostMatrix::from_project(&project);
    assert_eq!(matrix.size(), 2);
    assert_eq!(matrix.cost(&loc("loc-a"), &loc("loc-b")), None);
    assert_eq!(matrix.cost(&loc("loc-b"), &loc("loc-a")), None);
    assert_eq!(matrix.cost(&loc("loc-a"), &loc("loc-a")), Some(0.0));
    assert_eq!(matrix.cost(&loc("loc-b"), &loc("loc-b")), Some(0.0));

    let empty = Project::default();
    let empty_graph = RouteGraph::from_project(&empty);
    assert!(empty_graph.locations.is_empty());
    assert!(empty_graph.edges.is_empty());
    assert_eq!(
        k_shortest_routes(&empty_graph, &loc("loc-a"), &loc("loc-b"), 1),
        Err(RouteError::UnknownSource(loc("loc-a")))
    );
    let empty_matrix = CostMatrix::from_project(&empty);
    assert_eq!(empty_matrix.size(), 0);
    assert!(empty_matrix.costs.is_empty());
    assert_eq!(empty_matrix.cost(&loc("loc-a"), &loc("loc-b")), None);
    assert_eq!(empty_matrix.cost_at(0, 0), None);
    assert_eq!(empty_matrix.index_of(&loc("loc-a")), None);
}

#[test]
fn parallel_edges_and_ties_are_ordered_by_cost_then_path_id() {
    let locations = vec![
        location("loc-s", vec![anchor("pin-s", 0.5, 0.5)]),
        location("loc-t", vec![anchor("pin-t", 0.5, 0.5)]),
    ];
    let atlas = project(
        "Параллельные",
        locations.clone(),
        vec![
            path("way-b", "pin-s", "pin-t", 10.0),
            path("way-c", "pin-s", "pin-t", 12.0),
            path("way-a", "pin-s", "pin-t", 10.0),
        ],
    );
    let graph = RouteGraph::from_project(&atlas);
    let routes = alternative_routes(&graph, &loc("loc-s"), &loc("loc-t"))
        .expect("parallel edges give routes");
    assert_eq!(routes.len(), 3);
    assert_eq!(
        routes.iter().map(Route::path_ids).collect::<Vec<_>>(),
        vec![vec![way("way-a")], vec![way("way-b")], vec![way("way-c")],]
    );
    assert_eq!(
        routes
            .iter()
            .map(|route| route.total_hours)
            .collect::<Vec<_>>(),
        vec![10.0, 10.0, 12.0]
    );
    let shortest = shortest_route(&graph, &loc("loc-s"), &loc("loc-t")).expect("shortest exists");
    assert_eq!(shortest.path_ids(), vec![way("way-a")]);

    let reordered = project(
        "Параллельные",
        locations,
        vec![
            path("way-c", "pin-s", "pin-t", 12.0),
            path("way-a", "pin-s", "pin-t", 10.0),
            path("way-b", "pin-s", "pin-t", 10.0),
        ],
    );
    let reordered_routes = alternative_routes(
        &RouteGraph::from_project(&reordered),
        &loc("loc-s"),
        &loc("loc-t"),
    )
    .expect("routes exist");
    assert_eq!(
        reordered_routes
            .iter()
            .map(Route::path_ids)
            .collect::<Vec<_>>(),
        vec![vec![way("way-a")], vec![way("way-b")], vec![way("way-c")],],
        "PathId tie-break is independent of project path order"
    );
}

#[test]
fn equal_cost_routes_are_ordered_lexicographically_by_path_ids() {
    let project = project(
        "Ничья",
        vec![
            location("loc-s", vec![anchor("pin-s", 0.5, 0.5)]),
            location("loc-a", vec![anchor("pin-a", 0.5, 0.5)]),
            location("loc-t", vec![anchor("pin-t", 0.5, 0.5)]),
        ],
        vec![
            path("way-z", "pin-s", "pin-t", 20.0),
            path("way-a", "pin-s", "pin-a", 10.0),
            path("way-b", "pin-a", "pin-t", 10.0),
        ],
    );
    let graph = RouteGraph::from_project(&project);
    let routes = alternative_routes(&graph, &loc("loc-s"), &loc("loc-t")).expect("routes exist");
    assert_eq!(routes.len(), 2);
    assert_eq!(
        routes[0].path_ids(),
        vec![way("way-a"), way("way-b")],
        "two-leg route with lexicographically smaller PathId sequence goes first"
    );
    assert_close(routes[0].total_hours, 20.0, EPS, "two-leg total");
    assert_eq!(routes[0].legs.len(), 2);
    assert_eq!(routes[0].legs[0].from_location, loc("loc-s"));
    assert_eq!(routes[0].legs[0].to_location, loc("loc-a"));
    assert_eq!(routes[0].legs[1].from_location, loc("loc-a"));
    assert_eq!(routes[0].legs[1].to_location, loc("loc-t"));
    assert_eq!(routes[1].path_ids(), vec![way("way-z")]);
    assert_close(routes[1].total_hours, 20.0, EPS, "direct route total");
    let shortest = shortest_route(&graph, &loc("loc-s"), &loc("loc-t")).expect("shortest exists");
    assert_eq!(
        shortest.path_ids(),
        vec![way("way-a"), way("way-b")],
        "Dijkstra tie-break also prefers the smaller PathId sequence"
    );
}

#[test]
fn limit_five_alternatives_and_no_duplicate_sequences() {
    let paths: Vec<Path> = (0..7)
        .map(|index| {
            path(
                &format!("way-{index}"),
                "pin-s",
                "pin-t",
                10.0 + index as f32,
            )
        })
        .collect();
    let project = project(
        "Лимит",
        vec![
            location("loc-s", vec![anchor("pin-s", 0.5, 0.5)]),
            location("loc-t", vec![anchor("pin-t", 0.5, 0.5)]),
        ],
        paths,
    );
    let graph = RouteGraph::from_project(&project);
    let routes = alternative_routes(&graph, &loc("loc-s"), &loc("loc-t")).expect("routes exist");
    assert_eq!(routes.len(), MAX_ROUTE_ALTERNATIVES);
    assert_eq!(routes.len(), 5);
    let sequences: HashSet<Vec<PathId>> = routes.iter().map(Route::path_ids).collect();
    assert_eq!(sequences.len(), routes.len(), "no duplicate edge sequences");
    for (index, route) in routes.iter().enumerate() {
        assert_eq!(route.path_ids(), vec![way(&format!("way-{index}"))]);
        assert_close(
            route.total_hours,
            10.0 + index as f32,
            EPS,
            "routes ordered by ascending cost",
        );
    }
    let four = k_shortest_routes(&graph, &loc("loc-s"), &loc("loc-t"), 4).expect("k = 4");
    assert_eq!(four.len(), 4);
    assert!(four.iter().all(|route| route.total_hours <= 14.0));
}

#[test]
fn matrix_demo_project_is_directed_with_zero_diagonal() {
    let project = demo_project();
    let matrix = CostMatrix::from_project(&project);
    assert_eq!(matrix.size(), 3);
    assert_eq!(
        matrix.locations,
        vec![loc("loc-pass"), loc("loc-harbor"), loc("loc-observatory")]
    );
    assert_eq!(matrix.costs.len(), 3);
    assert!(matrix.costs.iter().all(|row| row.len() == 3));
    for location in &matrix.locations {
        assert_eq!(
            matrix.cost(location, location),
            Some(0.0),
            "diagonal is zero"
        );
    }
    assert_eq!(
        matrix.cost(&loc("loc-pass"), &loc("loc-harbor")),
        Some(72.0)
    );
    assert_eq!(
        matrix.cost(&loc("loc-harbor"), &loc("loc-observatory")),
        Some(8.0),
        "north harbor → observatory = 8"
    );
    assert_eq!(
        matrix.cost(&loc("loc-pass"), &loc("loc-observatory")),
        Some(48.0),
        "direct 48 beats salt+forgotten 80"
    );
    assert_eq!(
        matrix.cost(&loc("loc-observatory"), &loc("loc-harbor")),
        None,
        "reverse direction has no path"
    );
    assert_eq!(matrix.cost(&loc("loc-observatory"), &loc("loc-pass")), None);
    assert_eq!(matrix.cost(&loc("loc-harbor"), &loc("loc-pass")), None);
    assert_eq!(matrix.cost(&loc("loc-missing"), &loc("loc-pass")), None);
    assert_eq!(matrix.cost(&loc("loc-pass"), &loc("loc-missing")), None);
    assert_eq!(matrix.index_of(&loc("loc-pass")), Some(0));
    assert_eq!(matrix.index_of(&loc("loc-harbor")), Some(1));
    assert_eq!(matrix.index_of(&loc("loc-observatory")), Some(2));
    assert_eq!(matrix.index_of(&loc("loc-missing")), None);
    assert_eq!(matrix.cost_at(0, 2), Some(48.0));
    assert_eq!(matrix.cost_at(2, 0), None);
    assert_eq!(matrix.cost_at(1, 1), Some(0.0));
    assert_eq!(matrix.cost_at(3, 0), None);
    assert_eq!(matrix.cost_at(0, 3), None);
    let graph = RouteGraph::from_project(&project);
    assert_eq!(CostMatrix::from_graph(&graph), matrix);
    assert_eq!(floyd_warshall(&graph), matrix);
    assert_eq!(matrix.costs[0][2], Some(48.0));
}

#[test]
fn matrix_respects_direction_parallel_minimum_loops_and_shortest_paths() {
    let locations = vec![
        location("loc-a", vec![anchor("pin-a", 0.5, 0.5)]),
        location("loc-b", vec![anchor("pin-b", 0.5, 0.5)]),
        location("loc-c", vec![anchor("pin-c", 0.5, 0.5)]),
        location("loc-d", vec![anchor("pin-d", 0.5, 0.5)]),
        location("loc-e", vec![anchor("pin-e", 0.5, 0.5)]),
        location("loc-f", vec![anchor("pin-f", 0.5, 0.5)]),
    ];
    let paths = vec![
        path("way-a-b-slow", "pin-a", "pin-b", 30.0),
        path("way-a-b-fast", "pin-a", "pin-b", 10.0),
        path("way-a-c", "pin-a", "pin-c", 4.0),
        path("way-c-b", "pin-c", "pin-b", 3.0),
        path("way-b-d", "pin-b", "pin-d", 2.0),
        path("way-loop-a", "pin-a", "pin-a", 1.0),
        path("way-e-f", "pin-e", "pin-f", 5.0),
        path("way-f-e", "pin-f", "pin-e", 6.0),
    ];
    let matrix = CostMatrix::from_project(&project("Матрица", locations, paths));

    assert_eq!(matrix.size(), 6);
    assert_eq!(
        matrix.cost(&loc("loc-a"), &loc("loc-b")),
        Some(7.0),
        "a→c→b = 4+3 = 7 beats direct 10 and 30"
    );
    assert_eq!(matrix.cost(&loc("loc-a"), &loc("loc-c")), Some(4.0));
    assert_eq!(
        matrix.cost(&loc("loc-a"), &loc("loc-d")),
        Some(9.0),
        "a→c→b→d = 4+3+2 = 9"
    );
    assert_eq!(matrix.cost(&loc("loc-c"), &loc("loc-b")), Some(3.0));
    assert_eq!(matrix.cost(&loc("loc-c"), &loc("loc-d")), Some(5.0));
    assert_eq!(matrix.cost(&loc("loc-b"), &loc("loc-d")), Some(2.0));
    assert_eq!(matrix.cost(&loc("loc-b"), &loc("loc-a")), None);
    assert_eq!(matrix.cost(&loc("loc-c"), &loc("loc-a")), None);
    assert_eq!(matrix.cost(&loc("loc-d"), &loc("loc-c")), None);
    assert_eq!(matrix.cost(&loc("loc-d"), &loc("loc-a")), None);
    assert_eq!(
        matrix.cost(&loc("loc-a"), &loc("loc-a")),
        Some(0.0),
        "loop does not change the zero diagonal"
    );
    assert_eq!(
        matrix.cost(&loc("loc-a"), &loc("loc-e")),
        None,
        "disconnected component is unreachable"
    );
    assert_eq!(matrix.cost(&loc("loc-e"), &loc("loc-f")), Some(5.0));
    assert_eq!(matrix.cost(&loc("loc-f"), &loc("loc-e")), Some(6.0));
    assert_eq!(
        matrix.cost(&loc("loc-e"), &loc("loc-e")),
        Some(0.0),
        "positive cycle does not change the zero diagonal"
    );
    assert_eq!(matrix.cost(&loc("loc-f"), &loc("loc-f")), Some(0.0));
    assert_eq!(matrix.cost(&loc("loc-e"), &loc("loc-a")), None);
}

#[test]
fn parallel_paths_same_anchor_pair_include_bidirectional_routes_and_minimum_matrix_cost() {
    let mut bidi = path("way-bidi", "pin-s", "pin-t", 12.0);
    bidi.bidirectional = true;
    let atlas = project(
        "Параллельные и двунаправленный",
        vec![
            location("loc-s", vec![anchor("pin-s", 0.5, 0.5)]),
            location("loc-t", vec![anchor("pin-t", 0.5, 0.5)]),
        ],
        vec![
            path("way-slow", "pin-s", "pin-t", 30.0),
            bidi,
            path("way-fast", "pin-s", "pin-t", 7.0),
        ],
    );
    let graph = RouteGraph::from_project(&atlas);
    assert_eq!(
        graph.edges.len(),
        4,
        "slow + bidirectional (forward/reverse) + fast"
    );
    let forward_ids: Vec<PathId> = graph
        .outgoing_edges(&loc("loc-s"))
        .into_iter()
        .map(|edge| edge.path_id.clone())
        .collect();
    assert_eq!(
        forward_ids,
        vec![way("way-slow"), way("way-bidi"), way("way-fast")]
    );

    let routes = alternative_routes(&graph, &loc("loc-s"), &loc("loc-t")).expect("routes exist");
    assert_eq!(routes.len(), 3, "each parallel path is a separate route");
    let summary: Vec<(Vec<PathId>, f32)> = routes
        .iter()
        .map(|route| (route.path_ids(), route.total_hours))
        .collect();
    assert_eq!(
        summary,
        vec![
            (vec![way("way-fast")], 7.0),
            (vec![way("way-bidi")], 12.0),
            (vec![way("way-slow")], 30.0),
        ]
    );
    for route in &routes {
        assert_eq!(route.from, loc("loc-s"));
        assert_eq!(route.to, loc("loc-t"));
        assert_eq!(route.legs.len(), 1);
        assert_eq!(
            route.legs[0].hours, route.total_hours,
            "single-leg route total"
        );
    }
    let shortest = shortest_route(&graph, &loc("loc-s"), &loc("loc-t")).expect("shortest exists");
    assert_eq!(shortest.path_ids(), vec![way("way-fast")]);

    let backward = alternative_routes(&graph, &loc("loc-t"), &loc("loc-s")).expect("routes exist");
    assert_eq!(backward.len(), 1);
    assert_eq!(backward[0].path_ids(), vec![way("way-bidi")]);
    assert_eq!(backward[0].total_hours, 12.0);

    let matrix = CostMatrix::from_project(&atlas);
    assert_eq!(
        matrix.cost(&loc("loc-s"), &loc("loc-t")),
        Some(7.0),
        "matrix takes the minimum over parallel paths"
    );
    assert_eq!(
        matrix.cost(&loc("loc-t"), &loc("loc-s")),
        Some(12.0),
        "only the bidirectional parallel path provides the reverse edge"
    );
    assert_eq!(matrix.cost(&loc("loc-s"), &loc("loc-s")), Some(0.0));
}

#[test]
fn parallel_paths_via_different_anchors_between_same_locations_are_distinct_routes() {
    let atlas = project(
        "Разные якоря",
        vec![
            location(
                "loc-a",
                vec![anchor("pin-a1", 0.3, 0.3), anchor("pin-a2", 0.7, 0.7)],
            ),
            location(
                "loc-b",
                vec![anchor("pin-b1", 0.3, 0.3), anchor("pin-b2", 0.7, 0.7)],
            ),
            location(
                "loc-c",
                vec![anchor("pin-c1", 0.5, 0.5), anchor("pin-c2", 0.2, 0.8)],
            ),
        ],
        vec![
            path("way-a1-b1", "pin-a1", "pin-b1", 5.0),
            path("way-a1-b2", "pin-a1", "pin-b2", 9.0),
            path("way-a2-b1", "pin-a2", "pin-b1", 4.0),
            path("way-a-c", "pin-a1", "pin-c1", 2.0),
            path("way-c-b", "pin-c1", "pin-b1", 4.0),
        ],
    );
    let graph = RouteGraph::from_project(&atlas);
    assert_eq!(graph.edges.len(), 5);
    let routes = alternative_routes(&graph, &loc("loc-a"), &loc("loc-b")).expect("routes exist");
    assert_eq!(routes.len(), 4);
    let summary: Vec<(Vec<PathId>, f32)> = routes
        .iter()
        .map(|route| (route.path_ids(), route.total_hours))
        .collect();
    assert_eq!(
        summary,
        vec![
            (vec![way("way-a2-b1")], 4.0),
            (vec![way("way-a1-b1")], 5.0),
            (vec![way("way-a-c"), way("way-c-b")], 6.0),
            (vec![way("way-a1-b2")], 9.0),
        ],
        "parallel paths through different anchors are neither merged nor deduplicated"
    );
    for route in &routes {
        assert_eq!(route.from, loc("loc-a"));
        assert_eq!(route.to, loc("loc-b"));
        assert_eq!(route.legs.len(), route.path_ids().len());
        for pair in route.legs.windows(2) {
            assert_eq!(pair[0].to_location, pair[1].from_location);
        }
        assert_close(
            route.legs.iter().map(|leg| leg.hours).sum::<f32>(),
            route.total_hours,
            EPS,
            "total equals the sum of legs",
        );
    }
    let shortest = shortest_route(&graph, &loc("loc-a"), &loc("loc-b")).expect("shortest exists");
    assert_eq!(shortest.path_ids(), vec![way("way-a2-b1")]);

    let matrix = CostMatrix::from_project(&atlas);
    assert_eq!(
        matrix.cost(&loc("loc-a"), &loc("loc-b")),
        Some(4.0),
        "minimum across anchor pairs and the two-leg route"
    );
    assert_eq!(matrix.cost(&loc("loc-a"), &loc("loc-c")), Some(2.0));
    assert_eq!(matrix.cost(&loc("loc-c"), &loc("loc-b")), Some(4.0));
    assert_eq!(matrix.cost(&loc("loc-b"), &loc("loc-a")), None);
}

#[test]
fn visible_project_filters_hidden_paths_and_locations_before_routing() {
    let mut hidden_path = path("way-hidden", "pin-a", "pin-b", 1.0);
    hidden_path.hidden = true;
    let mut hidden_location = location("loc-hidden", vec![anchor("pin-hidden", 0.5, 0.5)]);
    hidden_location.group_id = Some(GroupId::from("grp-hidden"));
    let atlas = Project {
        title: "Скрытые до маршрутов".to_owned(),
        locations: vec![
            location("loc-a", vec![anchor("pin-a", 0.5, 0.5)]),
            location("loc-b", vec![anchor("pin-b", 0.5, 0.5)]),
            hidden_location,
        ],
        paths: vec![
            path("way-visible", "pin-a", "pin-b", 10.0),
            hidden_path,
            path("way-to-hidden", "pin-a", "pin-hidden", 0.5),
        ],
        notes: Vec::new(),
        groups: vec![Group {
            id: GroupId::from("grp-hidden"),
            name: "Скрытая группа".to_owned(),
            color: GroupColor::Gold,
            parent_id: None,
            hidden: true,
            locked: false,
        }],
    };

    let full_graph = RouteGraph::from_project(&atlas);
    assert_eq!(
        full_graph.locations.len(),
        3,
        "RouteGraph itself does not filter hidden objects"
    );
    assert_eq!(
        full_graph.edges.len(),
        3,
        "callers must pass visible_project(project)"
    );
    let full_routes = alternative_routes(&full_graph, &loc("loc-a"), &loc("loc-b"))
        .expect("full graph has routes");
    assert_eq!(full_routes[0].path_ids(), vec![way("way-hidden")]);
    assert_eq!(
        CostMatrix::from_project(&atlas).cost(&loc("loc-a"), &loc("loc-b")),
        Some(1.0)
    );

    let visible = visible_project(&atlas);
    assert_eq!(
        visible.locations,
        vec![atlas.locations[0].clone(), atlas.locations[1].clone()],
        "hidden location (via group) is removed"
    );
    assert_eq!(
        visible.paths,
        vec![atlas.paths[0].clone()],
        "hidden path and path to the hidden location are removed"
    );
    assert_eq!(visible.groups, atlas.groups, "groups are preserved as is");

    let graph = RouteGraph::from_project(&visible);
    assert_eq!(graph.locations, vec![loc("loc-a"), loc("loc-b")]);
    assert_eq!(graph.edges.len(), 1);
    let routes = alternative_routes(&graph, &loc("loc-a"), &loc("loc-b")).expect("routes exist");
    assert_eq!(routes.len(), 1);
    assert_eq!(routes[0].path_ids(), vec![way("way-visible")]);
    assert_eq!(routes[0].total_hours, 10.0);
    assert_eq!(
        shortest_route(&graph, &loc("loc-a"), &loc("loc-b"))
            .expect("visible route exists")
            .path_ids(),
        vec![way("way-visible")]
    );

    let matrix = CostMatrix::from_project(&visible);
    assert_eq!(matrix.size(), 2);
    assert_eq!(matrix.cost(&loc("loc-a"), &loc("loc-b")), Some(10.0));
    assert_eq!(
        matrix.cost(&loc("loc-a"), &loc("loc-hidden")),
        None,
        "hidden location is absent from the visible matrix"
    );
    assert_eq!(matrix.index_of(&loc("loc-hidden")), None);
}
