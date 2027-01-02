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
        size: None,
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

fn node(id: &str) -> RouteNodeId {
    RouteNodeId::Location(loc(id))
}

fn anchor_node(id: &str) -> RouteNodeId {
    RouteNodeId::Anchor(AnchorId::from(id))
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
        .outgoing_edges(&node("loc-b"))
        .into_iter()
        .find(|edge| edge.to == node("loc-a"))
        .expect("reverse edge from bidирекционный path");
    assert_eq!(reverse.path_id, way("way-bidi"));
    assert_close(reverse.hours, 12.0, EPS, "reverse edge hours");

    let forward = shortest_route(&graph, &node("loc-a"), &node("loc-b")).expect("A -> B");
    let backward = shortest_route(&graph, &node("loc-b"), &node("loc-a")).expect("B -> A");
    assert_close(forward.total_hours, 12.0, EPS, "forward route");
    assert_close(backward.total_hours, 12.0, EPS, "backward route");
    assert_eq!(backward.path_ids(), vec![way("way-bidi")]);
    let via_c = shortest_route(&graph, &node("loc-b"), &node("loc-c")).expect("B -> C");
    assert_close(via_c.total_hours, 3.0, EPS, "one-way edge unchanged");

    let matrix = CostMatrix::from_project(&project);
    assert_close(
        matrix
            .cost(&node("loc-a"), &node("loc-b"))
            .expect("A->B cost"),
        12.0,
        EPS,
        "A -> B matrix",
    );
    assert_close(
        matrix
            .cost(&node("loc-b"), &node("loc-a"))
            .expect("B->A cost"),
        12.0,
        EPS,
        "B -> A matrix",
    );
    assert!(matrix.cost(&node("loc-c"), &node("loc-b")).is_none());
}

#[test]
fn route_graph_from_project_builds_vertices_and_edges() {
    let project = demo_project();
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
    assert_eq!(
        graph.edges[0],
        RouteEdge {
            path_id: way("way-salt"),
            from: node("loc-pass"),
            to: node("loc-harbor"),
            from_location: loc("loc-pass"),
            to_location: loc("loc-harbor"),
            hours: 72.0,
        }
    );
    assert_eq!(
        graph.edges[1],
        RouteEdge {
            path_id: way("way-contraband"),
            from: node("loc-pass"),
            to: node("loc-observatory"),
            from_location: loc("loc-pass"),
            to_location: loc("loc-observatory"),
            hours: 48.0,
        }
    );
    assert_eq!(
        graph.edges[2],
        RouteEdge {
            path_id: way("way-forgotten"),
            from: node("loc-harbor"),
            to: node("loc-observatory"),
            from_location: loc("loc-harbor"),
            to_location: loc("loc-observatory"),
            hours: 8.0,
        }
    );
    assert_eq!(graph.location_index(&loc("loc-pass")), Some(0));
    assert_eq!(graph.location_index(&loc("loc-harbor")), Some(1));
    assert_eq!(graph.location_index(&loc("loc-observatory")), Some(2));
    assert_eq!(graph.location_index(&loc("loc-missing")), None);

    let pass_outgoing: Vec<PathId> = graph
        .outgoing_edges(&node("loc-pass"))
        .into_iter()
        .map(|edge| edge.path_id.clone())
        .collect();
    assert_eq!(
        pass_outgoing,
        vec![way("way-salt"), way("way-contraband")],
        "outgoing edges keep project path order"
    );
    let harbor_outgoing: Vec<PathId> = graph
        .outgoing_edges(&node("loc-harbor"))
        .into_iter()
        .map(|edge| edge.path_id.clone())
        .collect();
    assert_eq!(harbor_outgoing, vec![way("way-forgotten")]);
    assert!(graph.outgoing_edges(&node("loc-observatory")).is_empty());
    assert!(graph.outgoing_edges(&node("loc-missing")).is_empty());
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

    assert_eq!(graph.nodes.len(), 3);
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
    assert_eq!(graph.edges[2].from, node("loc-b"));
    assert_eq!(graph.edges[2].to, node("loc-c"));
    let outgoing_a: Vec<PathId> = graph
        .outgoing_edges(&node("loc-a"))
        .into_iter()
        .map(|edge| edge.path_id.clone())
        .collect();
    assert_eq!(outgoing_a, vec![way("way-par-1"), way("way-par-2")]);
    assert!(graph.outgoing_edges(&node("loc-c")).is_empty());
}

#[test]
fn demo_graph_alternative_routes_return_48_and_80_hours() {
    let graph = RouteGraph::from_project(&demo_project());
    let routes = alternative_routes(&graph, &node("loc-pass"), &node("loc-observatory"))
        .expect("demo graph has routes");
    assert_eq!(routes.len(), 2);

    let direct = &routes[0];
    assert_eq!(direct.from, node("loc-pass"));
    assert_eq!(direct.to, node("loc-observatory"));
    assert_close(direct.total_hours, 48.0, EPS, "direct route total");
    assert_eq!(
        direct.legs,
        vec![RouteLeg {
            path_id: way("way-contraband"),
            from: node("loc-pass"),
            to: node("loc-observatory"),
            from_location: loc("loc-pass"),
            to_location: loc("loc-observatory"),
            hours: 48.0,
        }]
    );
    assert_eq!(direct.path_ids(), vec![way("way-contraband")]);

    let detour = &routes[1];
    assert_close(detour.total_hours, 80.0, EPS, "salt + forgotten total");
    assert_eq!(detour.from, node("loc-pass"));
    assert_eq!(detour.to, node("loc-observatory"));
    assert_eq!(detour.legs.len(), 2);
    assert_eq!(
        detour.legs[0],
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
        detour.legs[1],
        RouteLeg {
            path_id: way("way-forgotten"),
            from: node("loc-harbor"),
            to: node("loc-observatory"),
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

    let shortest = shortest_route(&graph, &node("loc-pass"), &node("loc-observatory"))
        .expect("shortest route exists");
    assert_eq!(shortest, *direct);
    assert_eq!(
        k_shortest_routes(&graph, &node("loc-pass"), &node("loc-observatory"), 1)
            .expect("k = 1 is allowed"),
        vec![direct.clone()]
    );
    assert_eq!(
        k_shortest_routes(&graph, &node("loc-pass"), &node("loc-observatory"), 5)
            .expect("k = 5 is allowed"),
        routes
    );
    let harbor_to_observatory =
        shortest_route(&graph, &node("loc-harbor"), &node("loc-observatory"))
            .expect("harbor → observatory exists");
    assert_eq!(harbor_to_observatory.total_hours, 8.0);
    assert_eq!(harbor_to_observatory.path_ids(), vec![way("way-forgotten")]);
    assert!(shortest_route(&graph, &node("loc-observatory"), &node("loc-harbor")).is_none());
    assert!(shortest_route(&graph, &node("loc-pass"), &node("loc-pass")).is_none());
    assert!(shortest_route(&graph, &node("loc-pass"), &node("loc-missing")).is_none());
    assert!(shortest_route(&graph, &node("loc-missing"), &node("loc-pass")).is_none());
}

#[test]
fn k_shortest_routes_handles_limits_identity_and_unknown_locations() {
    let graph = RouteGraph::from_project(&demo_project());
    let pass = node("loc-pass");
    let observatory = node("loc-observatory");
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
        k_shortest_routes(&graph, &node("loc-missing"), &observatory, 1),
        Err(RouteError::UnknownSource(node("loc-missing")))
    );
    assert_eq!(
        k_shortest_routes(&graph, &pass, &node("loc-missing"), 1),
        Err(RouteError::UnknownTarget(node("loc-missing")))
    );
    assert_eq!(
        k_shortest_routes(&graph, &node("loc-missing"), &observatory, 0),
        Err(RouteError::UnknownSource(node("loc-missing"))),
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
    assert_eq!(graph.nodes.len(), 2);
    assert!(graph.edges.is_empty());
    assert_eq!(
        k_shortest_routes(&graph, &node("loc-a"), &node("loc-b"), 5),
        Ok(Vec::new())
    );
    assert!(shortest_route(&graph, &node("loc-a"), &node("loc-b")).is_none());
    assert!(
        alternative_routes(&graph, &node("loc-a"), &node("loc-b"))
            .expect("unreachable pair is not an error")
            .is_empty()
    );
    let matrix = CostMatrix::from_project(&project);
    assert_eq!(matrix.size(), 2);
    assert_eq!(matrix.cost(&node("loc-a"), &node("loc-b")), None);
    assert_eq!(matrix.cost(&node("loc-b"), &node("loc-a")), None);
    assert_eq!(matrix.cost(&node("loc-a"), &node("loc-a")), Some(0.0));
    assert_eq!(matrix.cost(&node("loc-b"), &node("loc-b")), Some(0.0));

    let empty = Project::default();
    let empty_graph = RouteGraph::from_project(&empty);
    assert!(empty_graph.nodes.is_empty());
    assert!(empty_graph.edges.is_empty());
    assert_eq!(
        k_shortest_routes(&empty_graph, &node("loc-a"), &node("loc-b"), 1),
        Err(RouteError::UnknownSource(node("loc-a")))
    );
    let empty_matrix = CostMatrix::from_project(&empty);
    assert_eq!(empty_matrix.size(), 0);
    assert!(empty_matrix.costs.is_empty());
    assert_eq!(empty_matrix.cost(&node("loc-a"), &node("loc-b")), None);
    assert_eq!(empty_matrix.cost_at(0, 0), None);
    assert_eq!(empty_matrix.index_of(&node("loc-a")), None);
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
    let routes = alternative_routes(&graph, &node("loc-s"), &node("loc-t"))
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
    let shortest = shortest_route(&graph, &node("loc-s"), &node("loc-t")).expect("shortest exists");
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
        &node("loc-s"),
        &node("loc-t"),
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
    let routes = alternative_routes(&graph, &node("loc-s"), &node("loc-t")).expect("routes exist");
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
    let shortest = shortest_route(&graph, &node("loc-s"), &node("loc-t")).expect("shortest exists");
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
    let routes = alternative_routes(&graph, &node("loc-s"), &node("loc-t")).expect("routes exist");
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
    let four = k_shortest_routes(&graph, &node("loc-s"), &node("loc-t"), 4).expect("k = 4");
    assert_eq!(four.len(), 4);
    assert!(four.iter().all(|route| route.total_hours <= 14.0));
}

#[test]
fn matrix_demo_project_is_directed_with_zero_diagonal() {
    let project = demo_project();
    let matrix = CostMatrix::from_project(&project);
    assert_eq!(matrix.size(), 3);
    assert_eq!(
        matrix.nodes,
        vec![
            node("loc-pass"),
            node("loc-harbor"),
            node("loc-observatory")
        ]
    );
    assert_eq!(matrix.costs.len(), 3);
    assert!(matrix.costs.iter().all(|row| row.len() == 3));
    for location in &matrix.nodes {
        assert_eq!(
            matrix.cost(location, location),
            Some(0.0),
            "diagonal is zero"
        );
    }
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
        matrix.cost(&node("loc-pass"), &node("loc-observatory")),
        Some(48.0),
        "direct 48 beats salt+forgotten 80"
    );
    assert_eq!(
        matrix.cost(&node("loc-observatory"), &node("loc-harbor")),
        None,
        "reverse direction has no path"
    );
    assert_eq!(
        matrix.cost(&node("loc-observatory"), &node("loc-pass")),
        None
    );
    assert_eq!(matrix.cost(&node("loc-harbor"), &node("loc-pass")), None);
    assert_eq!(matrix.cost(&node("loc-missing"), &node("loc-pass")), None);
    assert_eq!(matrix.cost(&node("loc-pass"), &node("loc-missing")), None);
    assert_eq!(matrix.index_of(&node("loc-pass")), Some(0));
    assert_eq!(matrix.index_of(&node("loc-harbor")), Some(1));
    assert_eq!(matrix.index_of(&node("loc-observatory")), Some(2));
    assert_eq!(matrix.index_of(&node("loc-missing")), None);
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
        matrix.cost(&node("loc-a"), &node("loc-b")),
        Some(7.0),
        "a→c→b = 4+3 = 7 beats direct 10 and 30"
    );
    assert_eq!(matrix.cost(&node("loc-a"), &node("loc-c")), Some(4.0));
    assert_eq!(
        matrix.cost(&node("loc-a"), &node("loc-d")),
        Some(9.0),
        "a→c→b→d = 4+3+2 = 9"
    );
    assert_eq!(matrix.cost(&node("loc-c"), &node("loc-b")), Some(3.0));
    assert_eq!(matrix.cost(&node("loc-c"), &node("loc-d")), Some(5.0));
    assert_eq!(matrix.cost(&node("loc-b"), &node("loc-d")), Some(2.0));
    assert_eq!(matrix.cost(&node("loc-b"), &node("loc-a")), None);
    assert_eq!(matrix.cost(&node("loc-c"), &node("loc-a")), None);
    assert_eq!(matrix.cost(&node("loc-d"), &node("loc-c")), None);
    assert_eq!(matrix.cost(&node("loc-d"), &node("loc-a")), None);
    assert_eq!(
        matrix.cost(&node("loc-a"), &node("loc-a")),
        Some(0.0),
        "loop does not change the zero diagonal"
    );
    assert_eq!(
        matrix.cost(&node("loc-a"), &node("loc-e")),
        None,
        "disconnected component is unreachable"
    );
    assert_eq!(matrix.cost(&node("loc-e"), &node("loc-f")), Some(5.0));
    assert_eq!(matrix.cost(&node("loc-f"), &node("loc-e")), Some(6.0));
    assert_eq!(
        matrix.cost(&node("loc-e"), &node("loc-e")),
        Some(0.0),
        "positive cycle does not change the zero diagonal"
    );
    assert_eq!(matrix.cost(&node("loc-f"), &node("loc-f")), Some(0.0));
    assert_eq!(matrix.cost(&node("loc-e"), &node("loc-a")), None);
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
        .outgoing_edges(&node("loc-s"))
        .into_iter()
        .map(|edge| edge.path_id.clone())
        .collect();
    assert_eq!(
        forward_ids,
        vec![way("way-slow"), way("way-bidi"), way("way-fast")]
    );

    let routes = alternative_routes(&graph, &node("loc-s"), &node("loc-t")).expect("routes exist");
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
        assert_eq!(route.from, node("loc-s"));
        assert_eq!(route.to, node("loc-t"));
        assert_eq!(route.legs.len(), 1);
        assert_eq!(
            route.legs[0].hours, route.total_hours,
            "single-leg route total"
        );
    }
    let shortest = shortest_route(&graph, &node("loc-s"), &node("loc-t")).expect("shortest exists");
    assert_eq!(shortest.path_ids(), vec![way("way-fast")]);

    let backward =
        alternative_routes(&graph, &node("loc-t"), &node("loc-s")).expect("routes exist");
    assert_eq!(backward.len(), 1);
    assert_eq!(backward[0].path_ids(), vec![way("way-bidi")]);
    assert_eq!(backward[0].total_hours, 12.0);

    let matrix = CostMatrix::from_project(&atlas);
    assert_eq!(
        matrix.cost(&node("loc-s"), &node("loc-t")),
        Some(7.0),
        "matrix takes the minimum over parallel paths"
    );
    assert_eq!(
        matrix.cost(&node("loc-t"), &node("loc-s")),
        Some(12.0),
        "only the bidirectional parallel path provides the reverse edge"
    );
    assert_eq!(matrix.cost(&node("loc-s"), &node("loc-s")), Some(0.0));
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
    let routes = alternative_routes(&graph, &node("loc-a"), &node("loc-b")).expect("routes exist");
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
        assert_eq!(route.from, node("loc-a"));
        assert_eq!(route.to, node("loc-b"));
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
    let shortest = shortest_route(&graph, &node("loc-a"), &node("loc-b")).expect("shortest exists");
    assert_eq!(shortest.path_ids(), vec![way("way-a2-b1")]);

    let matrix = CostMatrix::from_project(&atlas);
    assert_eq!(
        matrix.cost(&node("loc-a"), &node("loc-b")),
        Some(4.0),
        "minimum across anchor pairs and the two-leg route"
    );
    assert_eq!(matrix.cost(&node("loc-a"), &node("loc-c")), Some(2.0));
    assert_eq!(matrix.cost(&node("loc-c"), &node("loc-b")), Some(4.0));
    assert_eq!(matrix.cost(&node("loc-b"), &node("loc-a")), None);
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
        full_graph.nodes.len(),
        3,
        "RouteGraph itself does not filter hidden objects"
    );
    assert_eq!(
        full_graph.edges.len(),
        3,
        "callers must pass visible_project(project)"
    );
    let full_routes = alternative_routes(&full_graph, &node("loc-a"), &node("loc-b"))
        .expect("full graph has routes");
    assert_eq!(full_routes[0].path_ids(), vec![way("way-hidden")]);
    assert_eq!(
        CostMatrix::from_project(&atlas).cost(&node("loc-a"), &node("loc-b")),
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
    assert_eq!(graph.nodes, vec![node("loc-a"), node("loc-b")]);
    assert_eq!(graph.edges.len(), 1);
    let routes = alternative_routes(&graph, &node("loc-a"), &node("loc-b")).expect("routes exist");
    assert_eq!(routes.len(), 1);
    assert_eq!(routes[0].path_ids(), vec![way("way-visible")]);
    assert_eq!(routes[0].total_hours, 10.0);
    assert_eq!(
        shortest_route(&graph, &node("loc-a"), &node("loc-b"))
            .expect("visible route exists")
            .path_ids(),
        vec![way("way-visible")]
    );

    let matrix = CostMatrix::from_project(&visible);
    assert_eq!(matrix.size(), 2);
    assert_eq!(matrix.cost(&node("loc-a"), &node("loc-b")), Some(10.0));
    assert_eq!(
        matrix.cost(&node("loc-a"), &node("loc-hidden")),
        None,
        "hidden location is absent from the visible matrix"
    );
    assert_eq!(matrix.index_of(&node("loc-hidden")), None);
}

#[test]
fn route_node_id_helpers_display_and_conversions() {
    let location_id = loc("loc-a");
    let location_node = node("loc-a");
    assert_eq!(location_node, RouteNodeId::Location(location_id.clone()));
    assert_eq!(location_node, RouteNodeId::from(location_id.clone()));
    assert_eq!(location_node, RouteNodeId::location(location_id.clone()));
    assert_eq!(location_node.to_string(), "loc-a");
    assert_eq!(location_node.as_location(), Some(&location_id));
    assert_eq!(location_node.as_anchor(), None);

    let anchor_id = AnchorId::from("pin-a");
    let anchor_node_id = anchor_node("pin-a");
    assert_eq!(anchor_node_id, RouteNodeId::Anchor(anchor_id.clone()));
    assert_eq!(anchor_node_id, RouteNodeId::from(anchor_id.clone()));
    assert_eq!(anchor_node_id, RouteNodeId::anchor(anchor_id.clone()));
    assert_eq!(anchor_node_id.to_string(), "pin-a");
    assert_eq!(anchor_node_id.as_anchor(), Some(&anchor_id));
    assert_eq!(anchor_node_id.as_location(), None);

    let source_error = RouteError::UnknownSource(anchor_node("pin-missing"));
    assert_eq!(
        source_error,
        RouteError::UnknownSource(RouteNodeId::Anchor(AnchorId::from("pin-missing")))
    );
    assert!(source_error.to_string().contains("pin-missing"));
    let target_error = RouteError::UnknownTarget(node("loc-missing"));
    assert_eq!(
        target_error,
        RouteError::UnknownTarget(RouteNodeId::Location(loc("loc-missing")))
    );
    assert!(target_error.to_string().contains("loc-missing"));
}

#[test]
fn point_graph_includes_same_location_edges_and_preserves_parallel_and_bidirectional() {
    let mut bidi = path("way-bidi", "pin-b1", "pin-a2", 12.0);
    bidi.bidirectional = true;
    let project = project(
        "Точечный граф",
        vec![
            location(
                "loc-a",
                vec![anchor("pin-a1", 0.2, 0.2), anchor("pin-a2", 0.8, 0.8)],
            ),
            location(
                "loc-b",
                vec![anchor("pin-b1", 0.2, 0.2), anchor("pin-b2", 0.8, 0.8)],
            ),
            location("loc-c", vec![anchor("pin-c", 0.5, 0.5)]),
        ],
        vec![
            path("way-same-location", "pin-a1", "pin-a2", 4.0),
            path("way-loop-same-anchor", "pin-a1", "pin-a1", 1.0),
            path("way-missing-from", "pin-missing", "pin-a2", 2.0),
            path("way-missing-to", "pin-a1", "pin-missing", 2.0),
            path("way-zero", "pin-a1", "pin-b1", 0.0),
            path("way-negative", "pin-a1", "pin-b1", -3.0),
            path("way-nan", "pin-a1", "pin-b1", f32::NAN),
            path("way-infinite", "pin-a1", "pin-b1", f32::INFINITY),
            path("way-par-1", "pin-a1", "pin-b1", 10.0),
            path("way-par-2", "pin-a1", "pin-b1", 15.0),
            bidi,
        ],
    );
    let graph = RouteGraph::from_project_points(&project);
    assert_eq!(
        graph.nodes,
        vec![
            anchor_node("pin-a1"),
            anchor_node("pin-a2"),
            anchor_node("pin-b1"),
            anchor_node("pin-b2"),
            anchor_node("pin-c"),
        ],
        "all anchors become nodes in location/anchor order, including isolated ones"
    );
    let edge_ids: Vec<PathId> = graph
        .edges
        .iter()
        .map(|edge| edge.path_id.clone())
        .collect();
    assert_eq!(
        edge_ids,
        vec![
            way("way-same-location"),
            way("way-par-1"),
            way("way-par-2"),
            way("way-bidi"),
            way("way-bidi"),
        ],
        "same-location path, parallel edges and bidirectional pair are kept; loops/missing/invalid hours are skipped"
    );
    let same_location = &graph.edges[0];
    assert_eq!(same_location.from, anchor_node("pin-a1"));
    assert_eq!(same_location.to, anchor_node("pin-a2"));
    assert_eq!(same_location.from_location, loc("loc-a"));
    assert_eq!(same_location.to_location, loc("loc-a"));
    assert_eq!(same_location.hours, 4.0);
    assert_eq!(graph.edges[1].from, anchor_node("pin-a1"));
    assert_eq!(graph.edges[1].to, anchor_node("pin-b1"));
    assert_eq!(graph.edges[1].from_location, loc("loc-a"));
    assert_eq!(graph.edges[1].to_location, loc("loc-b"));
    assert_eq!(graph.edges[1].hours, 10.0);
    assert_eq!(graph.edges[2].hours, 15.0);
    let forward = &graph.edges[3];
    assert_eq!(forward.from, anchor_node("pin-b1"));
    assert_eq!(forward.to, anchor_node("pin-a2"));
    assert_eq!(forward.from_location, loc("loc-b"));
    assert_eq!(forward.to_location, loc("loc-a"));
    let reverse = &graph.edges[4];
    assert_eq!(reverse.from, anchor_node("pin-a2"));
    assert_eq!(reverse.to, anchor_node("pin-b1"));
    assert_eq!(reverse.from_location, loc("loc-a"));
    assert_eq!(reverse.to_location, loc("loc-b"));
    assert_eq!(reverse.hours, 12.0);

    assert_eq!(graph.node_index(&anchor_node("pin-a1")), Some(0));
    assert_eq!(graph.node_index(&anchor_node("pin-c")), Some(4));
    assert_eq!(graph.node_index(&node("loc-a")), None);
    assert!(graph.outgoing_edges(&node("loc-a")).is_empty());
    assert_eq!(graph.location_index(&loc("loc-a")), None);
    let outgoing: Vec<PathId> = graph
        .outgoing_edges(&anchor_node("pin-a1"))
        .into_iter()
        .map(|edge| edge.path_id.clone())
        .collect();
    assert_eq!(
        outgoing,
        vec![way("way-same-location"), way("way-par-1"), way("way-par-2")],
        "outgoing edges of an anchor keep project path order"
    );

    // Граф локаций сохраняет прежнее поведение: путь внутри одной локации — петля.
    let location_graph = RouteGraph::from_project(&project);
    assert_eq!(
        location_graph.nodes,
        vec![node("loc-a"), node("loc-b"), node("loc-c")]
    );
    let location_edge_ids: Vec<PathId> = location_graph
        .edges
        .iter()
        .map(|edge| edge.path_id.clone())
        .collect();
    assert_eq!(
        location_edge_ids,
        vec![
            way("way-par-1"),
            way("way-par-2"),
            way("way-bidi"),
            way("way-bidi"),
        ],
        "location graph drops the same-location path as a loop"
    );
}

#[test]
fn point_alternatives_are_simple_ordered_limited_and_report_anchor_errors() {
    let atlas = project(
        "Точечные альтернативы",
        vec![
            location(
                "loc-a",
                vec![anchor("pin-a1", 0.2, 0.2), anchor("pin-a2", 0.8, 0.8)],
            ),
            location("loc-b", vec![anchor("pin-b", 0.5, 0.5)]),
        ],
        vec![
            path("way-direct", "pin-a1", "pin-b", 25.0),
            path("way-same", "pin-a1", "pin-a2", 10.0),
            path("way-second", "pin-a2", "pin-b", 10.0),
            path("way-back", "pin-b", "pin-a1", 1.0),
            path("way-back-a2", "pin-b", "pin-a2", 1.0),
        ],
    );
    let graph = RouteGraph::from_project_points(&atlas);
    let routes = alternative_routes(&graph, &anchor_node("pin-a1"), &anchor_node("pin-b"))
        .expect("point alternatives exist");
    assert_eq!(routes.len(), 2, "cyclic detours are not simple routes");
    assert_eq!(
        routes[0].path_ids(),
        vec![way("way-same"), way("way-second")]
    );
    assert_close(routes[0].total_hours, 20.0, EPS, "two-leg point route");
    assert_eq!(routes[0].from, anchor_node("pin-a1"));
    assert_eq!(routes[0].to, anchor_node("pin-b"));
    assert_eq!(
        routes[0].legs,
        vec![
            RouteLeg {
                path_id: way("way-same"),
                from: anchor_node("pin-a1"),
                to: anchor_node("pin-a2"),
                from_location: loc("loc-a"),
                to_location: loc("loc-a"),
                hours: 10.0,
            },
            RouteLeg {
                path_id: way("way-second"),
                from: anchor_node("pin-a2"),
                to: anchor_node("pin-b"),
                from_location: loc("loc-a"),
                to_location: loc("loc-b"),
                hours: 10.0,
            },
        ]
    );
    assert_eq!(routes[1].path_ids(), vec![way("way-direct")]);
    assert_close(routes[1].total_hours, 25.0, EPS, "direct point route");
    assert_eq!(routes[1].legs.len(), 1);
    assert_eq!(routes[1].legs[0].from, anchor_node("pin-a1"));
    assert_eq!(routes[1].legs[0].to, anchor_node("pin-b"));
    let owner_of = |node: &RouteNodeId| -> LocationId {
        match node {
            RouteNodeId::Location(id) => id.clone(),
            RouteNodeId::Anchor(anchor_id) => atlas
                .locations
                .iter()
                .find(|location| {
                    location
                        .anchors
                        .iter()
                        .any(|anchor| &anchor.id == anchor_id)
                })
                .expect("anchor owner exists")
                .id
                .clone(),
        }
    };
    for route in &routes {
        assert_eq!(route.from, anchor_node("pin-a1"));
        assert_eq!(route.to, anchor_node("pin-b"));
        let mut visited = vec![route.from.clone()];
        for leg in &route.legs {
            assert_eq!(
                visited.last(),
                Some(&leg.from),
                "legs form a contiguous point route: {route:?}"
            );
            assert!(
                !visited.contains(&leg.to),
                "route must be simple: {route:?}"
            );
            assert_ne!(leg.from, leg.to, "leg must connect different nodes");
            assert_eq!(leg.from_location, owner_of(&leg.from));
            assert_eq!(leg.to_location, owner_of(&leg.to));
            visited.push(leg.to.clone());
        }
        assert_eq!(
            visited.last(),
            Some(&route.to),
            "route ends at the target point: {route:?}"
        );
    }
    let shortest = shortest_route(&graph, &anchor_node("pin-a1"), &anchor_node("pin-b"))
        .expect("shortest point route exists");
    assert_eq!(
        shortest.path_ids(),
        vec![way("way-same"), way("way-second")]
    );
    assert!(
        shortest_route(&graph, &anchor_node("pin-a1"), &anchor_node("pin-a1")).is_none(),
        "same point in shortest_route yields None"
    );
    assert_eq!(
        k_shortest_routes(&graph, &anchor_node("pin-a1"), &anchor_node("pin-a1"), 3),
        Ok(Vec::new()),
        "same point in k_shortest_routes yields an empty list"
    );
    assert_eq!(
        k_shortest_routes(
            &graph,
            &anchor_node("pin-missing"),
            &anchor_node("pin-b"),
            1
        ),
        Err(RouteError::UnknownSource(anchor_node("pin-missing")))
    );
    assert_eq!(
        k_shortest_routes(&graph, &anchor_node("pin-a1"), &node("loc-missing"), 1),
        Err(RouteError::UnknownTarget(node("loc-missing")))
    );
    assert_eq!(
        alternative_routes(&graph, &anchor_node("pin-a1"), &anchor_node("pin-b"))
            .expect("alternatives"),
        k_shortest_routes(&graph, &anchor_node("pin-a1"), &anchor_node("pin-b"), 5)
            .expect("k = max")
    );

    // До пяти параллельных путей-точек, порядок cost → PathId, без дублей последовательностей.
    let parallel_paths: Vec<Path> = [
        ("way-0", 10.0_f32),
        ("way-1", 10.0),
        ("way-2", 12.0),
        ("way-3", 11.0),
        ("way-4", 13.0),
        ("way-5", 9.0),
        ("way-6", 14.0),
    ]
    .into_iter()
    .map(|(id, hours)| path(id, "pin-s", "pin-t", hours))
    .collect();
    let parallel = project(
        "Лимит точек",
        vec![
            location("loc-s", vec![anchor("pin-s", 0.5, 0.5)]),
            location("loc-t", vec![anchor("pin-t", 0.5, 0.5)]),
        ],
        parallel_paths,
    );
    let parallel_graph = RouteGraph::from_project_points(&parallel);
    let limited = alternative_routes(
        &parallel_graph,
        &anchor_node("pin-s"),
        &anchor_node("pin-t"),
    )
    .expect("parallel point routes exist");
    assert_eq!(limited.len(), MAX_ROUTE_ALTERNATIVES);
    assert_eq!(limited.len(), 5);
    assert_eq!(
        limited
            .iter()
            .map(|route| (route.path_ids(), route.total_hours))
            .collect::<Vec<_>>(),
        vec![
            (vec![way("way-5")], 9.0),
            (vec![way("way-0")], 10.0),
            (vec![way("way-1")], 10.0),
            (vec![way("way-3")], 11.0),
            (vec![way("way-2")], 12.0),
        ],
        "point alternatives are ordered by cost then PathId"
    );
    let sequences: HashSet<Vec<PathId>> = limited.iter().map(Route::path_ids).collect();
    assert_eq!(sequences.len(), limited.len(), "no duplicate sequences");
    let four = k_shortest_routes(
        &parallel_graph,
        &anchor_node("pin-s"),
        &anchor_node("pin-t"),
        4,
    )
    .expect("k = 4");
    assert_eq!(four.len(), 4);
    assert!(four.iter().all(|route| route.total_hours <= 11.0));
}

#[test]
fn cost_matrix_points_and_locations_cover_parallel_minimum_direction_and_unreachable() {
    let mut bidi = path("way-bidi", "pin-b1", "pin-a2", 12.0);
    bidi.bidirectional = true;
    let atlas = project(
        "Матрица точек и локаций",
        vec![
            location(
                "loc-a",
                vec![anchor("pin-a1", 0.2, 0.2), anchor("pin-a2", 0.8, 0.8)],
            ),
            location(
                "loc-b",
                vec![anchor("pin-b1", 0.2, 0.2), anchor("pin-b2", 0.8, 0.8)],
            ),
            location("loc-c", vec![anchor("pin-c", 0.5, 0.5)]),
        ],
        vec![
            path("way-same", "pin-a1", "pin-a2", 4.0),
            path("way-slow", "pin-a1", "pin-b1", 30.0),
            path("way-fast", "pin-a1", "pin-b1", 8.0),
            path("way-b2", "pin-a2", "pin-b2", 6.0),
            bidi,
        ],
    );
    let point_graph = RouteGraph::from_project_points(&atlas);
    let points = CostMatrix::from_project_points(&atlas);
    assert_eq!(
        points.nodes,
        vec![
            anchor_node("pin-a1"),
            anchor_node("pin-a2"),
            anchor_node("pin-b1"),
            anchor_node("pin-b2"),
            anchor_node("pin-c"),
        ]
    );
    assert_eq!(points.size(), 5);
    assert_eq!(CostMatrix::from_graph(&point_graph), points);
    assert_eq!(floyd_warshall(&point_graph), points);

    for node_id in &points.nodes {
        assert_eq!(
            points.cost(node_id, node_id),
            Some(0.0),
            "point matrix diagonal is zero for {node_id}"
        );
    }
    let a1 = anchor_node("pin-a1");
    let a2 = anchor_node("pin-a2");
    let b1 = anchor_node("pin-b1");
    let b2 = anchor_node("pin-b2");
    let c = anchor_node("pin-c");
    assert_eq!(
        points.cost(&a1, &a2),
        Some(4.0),
        "same-location path is an edge"
    );
    assert_eq!(
        points.cost(&a1, &b1),
        Some(8.0),
        "parallel point edges contribute the minimum"
    );
    assert_eq!(points.cost(&a1, &b2), Some(10.0), "a1→a2→b2 = 4 + 6 = 10");
    assert_eq!(
        points.cost(&a2, &b1),
        Some(12.0),
        "reverse bidirectional edge"
    );
    assert_eq!(points.cost(&a2, &b2), Some(6.0));
    assert_eq!(
        points.cost(&b1, &a2),
        Some(12.0),
        "forward bidirectional edge"
    );
    assert_eq!(points.cost(&b1, &b2), Some(18.0), "b1→a2→b2 = 12 + 6");
    assert_eq!(points.cost(&b1, &a1), None, "direction is respected");
    assert_eq!(points.cost(&b2, &a1), None);
    assert_eq!(points.cost(&c, &a1), None, "isolated point is unreachable");
    assert_eq!(points.cost(&a1, &c), None);
    assert_eq!(
        points.cost(&a1, &node("loc-a")),
        None,
        "location node is absent"
    );
    assert_eq!(
        points.cost(&RouteNodeId::Anchor(AnchorId::from("pin-missing")), &a1),
        None
    );
    assert_eq!(points.index_of(&a1), Some(0));
    assert_eq!(points.index_of(&c), Some(4));
    assert_eq!(points.index_of(&node("loc-a")), None);
    assert_eq!(points.cost_at(0, 3), Some(10.0));
    assert_eq!(points.cost_at(4, 0), None);
    assert_eq!(points.cost_at(5, 0), None);
    assert_eq!(points.cost_at(0, 5), None);

    let location_graph = RouteGraph::from_project(&atlas);
    let locations = CostMatrix::from_project(&atlas);
    assert_eq!(
        locations.nodes,
        vec![node("loc-a"), node("loc-b"), node("loc-c")]
    );
    assert_eq!(locations.size(), 3);
    assert_eq!(CostMatrix::from_graph(&location_graph), locations);
    assert_eq!(floyd_warshall(&location_graph), locations);
    for node_id in &locations.nodes {
        assert_eq!(
            locations.cost(node_id, node_id),
            Some(0.0),
            "location matrix diagonal is zero for {node_id}"
        );
    }
    assert_eq!(
        locations.cost(&node("loc-a"), &node("loc-b")),
        Some(6.0),
        "location matrix takes the minimum across all parallel paths and anchors"
    );
    assert_eq!(
        locations.cost(&node("loc-b"), &node("loc-a")),
        Some(12.0),
        "only the bidirectional path provides the reverse location edge"
    );
    assert_eq!(locations.cost(&node("loc-a"), &node("loc-c")), None);
    assert_eq!(locations.cost(&node("loc-c"), &node("loc-a")), None);
    assert_eq!(locations.cost(&a1, &b1), None, "anchor node is absent");
    assert_eq!(locations.index_of(&node("loc-a")), Some(0));
    assert_eq!(locations.index_of(&c), None);
    assert_eq!(locations.cost_at(0, 1), Some(6.0));
    assert_eq!(locations.cost_at(1, 0), Some(12.0));
    assert_eq!(locations.cost_at(3, 0), None);
}

#[test]
fn visible_project_filters_points_and_paths_before_point_graph() {
    let mut hidden_path = path("way-hidden", "pin-a1", "pin-a2", 1.0);
    hidden_path.hidden = true;
    let mut hidden_location = location("loc-hidden", vec![anchor("pin-hidden", 0.5, 0.5)]);
    hidden_location.group_id = Some(GroupId::from("grp-hidden"));
    let atlas = Project {
        title: "Скрытые точки".to_owned(),
        locations: vec![
            location(
                "loc-a",
                vec![anchor("pin-a1", 0.2, 0.2), anchor("pin-a2", 0.8, 0.8)],
            ),
            hidden_location,
        ],
        paths: vec![
            path("way-visible", "pin-a1", "pin-a2", 5.0),
            hidden_path,
            path("way-to-hidden", "pin-a1", "pin-hidden", 0.5),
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

    let full_graph = RouteGraph::from_project_points(&atlas);
    assert_eq!(
        full_graph.nodes,
        vec![
            anchor_node("pin-a1"),
            anchor_node("pin-a2"),
            anchor_node("pin-hidden"),
        ],
        "point graph itself does not filter hidden locations"
    );
    assert_eq!(full_graph.edges.len(), 3);
    assert_eq!(
        shortest_route(&full_graph, &anchor_node("pin-a1"), &anchor_node("pin-a2"))
            .expect("full route exists")
            .path_ids(),
        vec![way("way-hidden")]
    );
    assert_eq!(
        CostMatrix::from_project_points(&atlas)
            .cost(&anchor_node("pin-a1"), &anchor_node("pin-a2")),
        Some(1.0)
    );

    let visible = visible_project(&atlas);
    assert_eq!(visible.locations.len(), 1);
    assert_eq!(visible.paths.len(), 1);
    assert_eq!(visible.groups, atlas.groups);

    let graph = RouteGraph::from_project_points(&visible);
    assert_eq!(
        graph.nodes,
        vec![anchor_node("pin-a1"), anchor_node("pin-a2")]
    );
    assert_eq!(graph.edges.len(), 1);
    let routes = alternative_routes(&graph, &anchor_node("pin-a1"), &anchor_node("pin-a2"))
        .expect("visible point routes exist");
    assert_eq!(routes.len(), 1);
    assert_eq!(routes[0].path_ids(), vec![way("way-visible")]);
    assert_eq!(routes[0].total_hours, 5.0);
    assert_eq!(
        shortest_route(&graph, &anchor_node("pin-a1"), &anchor_node("pin-a2"))
            .expect("visible shortest point route exists")
            .path_ids(),
        vec![way("way-visible")]
    );

    let matrix = CostMatrix::from_project_points(&visible);
    assert_eq!(matrix.size(), 2);
    assert_eq!(
        matrix.cost(&anchor_node("pin-a1"), &anchor_node("pin-a2")),
        Some(5.0)
    );
    assert_eq!(matrix.index_of(&anchor_node("pin-a1")), Some(0));
    assert_eq!(matrix.index_of(&anchor_node("pin-hidden")), None);
    assert_eq!(
        matrix.cost(&anchor_node("pin-a1"), &anchor_node("pin-hidden")),
        None,
        "hidden anchor is absent from the visible point matrix"
    );
    assert_eq!(
        CostMatrix::from_project(&visible).nodes,
        vec![node("loc-a")],
        "hidden location is absent from the visible location matrix"
    );
}
