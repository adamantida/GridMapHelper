//! Альтернативные простые маршруты: Дейкстра и алгоритм Йена.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet};

use crate::model::{LocationId, MAX_ROUTE_ALTERNATIVES, PathId};

use super::graph::RouteGraph;

/// Шаг маршрута — одно ребро-путь между локациями.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteLeg {
    /// Путь, по которому идёт переход.
    pub path_id: PathId,
    /// Локация, из которой выходит переход.
    pub from_location: LocationId,
    /// Локация, в которую приходит переход.
    pub to_location: LocationId,
    /// Время перехода, часы.
    pub hours: f32,
}

/// Маршрут: суммарные часы и последовательность шагов.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    /// Локация-источник.
    pub from: LocationId,
    /// Локация-назначение.
    pub to: LocationId,
    /// Суммарное время в пути, часы (сумма часов шагов).
    pub total_hours: f32,
    /// Шаги маршрута по порядку.
    pub legs: Vec<RouteLeg>,
}

impl Route {
    /// Идентификаторы путей маршрута по порядку (для подсветки на полотне).
    pub fn path_ids(&self) -> Vec<PathId> {
        self.legs.iter().map(|leg| leg.path_id.clone()).collect()
    }
}

/// Ошибка запроса маршрутов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteError {
    /// Локация-источник отсутствует в графе.
    UnknownSource(LocationId),
    /// Локация-назначение отсутствует в графе.
    UnknownTarget(LocationId),
    /// Запрошено больше `MAX_ROUTE_ALTERNATIVES` маршрутов.
    TooManyAlternatives {
        /// Запрошенное число маршрутов.
        requested: usize,
        /// Допустимый максимум.
        max: usize,
    },
}

impl std::fmt::Display for RouteError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RouteError::UnknownSource(id) => {
                write!(formatter, "Локация-источник «{id}» не найдена")
            }
            RouteError::UnknownTarget(id) => {
                write!(formatter, "Локация-назначение «{id}» не найдена")
            }
            RouteError::TooManyAlternatives { requested, max } => write!(
                formatter,
                "Запрошено маршрутов: {requested}, допустимо не более {max}"
            ),
        }
    }
}

impl std::error::Error for RouteError {}

struct QueueState {
    cost: f64,
    path_ids: Vec<PathId>,
    node: usize,
    edges: Vec<usize>,
}

impl PartialEq for QueueState {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for QueueState {}

impl Ord for QueueState {
    fn cmp(&self, other: &Self) -> Ordering {
        // Обратный порядок: меньшая стоимость и лексикографически меньший
        // список PathId имеют больший приоритет в BinaryHeap.
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| other.path_ids.cmp(&self.path_ids))
            .then_with(|| other.node.cmp(&self.node))
    }
}

impl PartialOrd for QueueState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

struct Candidate {
    cost: f64,
    path_ids: Vec<PathId>,
    edges: Vec<usize>,
}

impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Candidate {}

impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| other.path_ids.cmp(&self.path_ids))
            .then_with(|| other.edges.cmp(&self.edges))
    }
}

impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn dijkstra(
    graph: &RouteGraph,
    source: usize,
    target: usize,
    banned_nodes: &[bool],
    banned_edges: &HashSet<usize>,
) -> Option<(f64, Vec<usize>)> {
    let count = graph.locations.len();
    if source >= count || target >= count {
        return None;
    }
    if banned_nodes.get(source).copied().unwrap_or(false)
        || banned_nodes.get(target).copied().unwrap_or(false)
    {
        return None;
    }
    if source == target {
        return Some((0.0, Vec::new()));
    }
    let mut heap: BinaryHeap<QueueState> = BinaryHeap::new();
    heap.push(QueueState {
        cost: 0.0,
        path_ids: Vec::new(),
        node: source,
        edges: Vec::new(),
    });
    let mut settled = vec![false; count];
    while let Some(state) = heap.pop() {
        if settled[state.node] {
            continue;
        }
        settled[state.node] = true;
        if state.node == target {
            return Some((state.cost, state.edges));
        }
        for &edge_index in graph.outgoing_indices(state.node) {
            if banned_edges.contains(&edge_index) {
                continue;
            }
            let Some(edge) = graph.edges.get(edge_index) else {
                continue;
            };
            let Some(next_node) = graph.location_index(&edge.to) else {
                continue;
            };
            if settled[next_node] || banned_nodes.get(next_node).copied().unwrap_or(false) {
                continue;
            }
            let next_cost = state.cost + f64::from(edge.hours);
            if !next_cost.is_finite() {
                continue;
            }
            let mut path_ids = state.path_ids.clone();
            path_ids.push(edge.path_id.clone());
            let mut edges = state.edges.clone();
            edges.push(edge_index);
            heap.push(QueueState {
                cost: next_cost,
                path_ids,
                node: next_node,
                edges,
            });
        }
    }
    None
}

fn build_route(graph: &RouteGraph, from: &LocationId, to: &LocationId, edges: &[usize]) -> Route {
    let mut legs = Vec::with_capacity(edges.len());
    let mut total_hours = 0.0f32;
    for &edge_index in edges {
        let Some(edge) = graph.edges.get(edge_index) else {
            continue;
        };
        total_hours += edge.hours;
        legs.push(RouteLeg {
            path_id: edge.path_id.clone(),
            from_location: edge.from.clone(),
            to_location: edge.to.clone(),
            hours: edge.hours,
        });
    }
    Route {
        from: from.clone(),
        to: to.clone(),
        total_hours,
        legs,
    }
}

fn edges_cost(graph: &RouteGraph, edges: &[usize]) -> f64 {
    edges
        .iter()
        .filter_map(|&edge_index| graph.edges.get(edge_index))
        .map(|edge| f64::from(edge.hours))
        .sum()
}

/// Кратчайший маршрут между локациями (Дейкстра).
///
/// Возвращает `None`, если локация отсутствует в графе, маршрут недостижим или
/// `from == to` (перемещение не требуется; для расчёта списка используйте
/// [`k_shortest_routes`], которая вернёт пустой список).
pub fn shortest_route(graph: &RouteGraph, from: &LocationId, to: &LocationId) -> Option<Route> {
    let source = graph.location_index(from)?;
    let target = graph.location_index(to)?;
    if source == target {
        return None;
    }
    let banned_nodes = vec![false; graph.locations.len()];
    let banned_edges = HashSet::new();
    let (_, edges) = dijkstra(graph, source, target, &banned_nodes, &banned_edges)?;
    Some(build_route(graph, from, to, &edges))
}

/// До `k` кратчайших простых маршрутов от `from` до `to` (Дейкстра + Йен).
///
/// `k` не может превышать `MAX_ROUTE_ALTERNATIVES = 5` (иначе
/// [`RouteError::TooManyAlternatives`]). Неизвестные локации дают
/// [`RouteError::UnknownSource`]/[`RouteError::UnknownTarget`]. Недостижимость,
/// `from == to` и `k == 0` дают `Ok(Vec::new())`.
///
/// Маршруты упорядочены по суммарной стоимости, при равенстве — лексикографически
/// по последовательности `PathId`. Параллельные рёбра считаются разными маршрутами;
/// дубликатов последовательностей рёбер в результате нет.
pub fn k_shortest_routes(
    graph: &RouteGraph,
    from: &LocationId,
    to: &LocationId,
    k: usize,
) -> Result<Vec<Route>, RouteError> {
    let Some(source) = graph.location_index(from) else {
        return Err(RouteError::UnknownSource(from.clone()));
    };
    let Some(target) = graph.location_index(to) else {
        return Err(RouteError::UnknownTarget(to.clone()));
    };
    if k > MAX_ROUTE_ALTERNATIVES {
        return Err(RouteError::TooManyAlternatives {
            requested: k,
            max: MAX_ROUTE_ALTERNATIVES,
        });
    }
    if k == 0 || source == target {
        return Ok(Vec::new());
    }
    let count = graph.locations.len();
    let no_banned_nodes = vec![false; count];
    let no_banned_edges = HashSet::new();
    let Some((_, first_edges)) =
        dijkstra(graph, source, target, &no_banned_nodes, &no_banned_edges)
    else {
        return Ok(Vec::new());
    };

    let mut accepted: Vec<Vec<usize>> = vec![first_edges.clone()];
    let mut accepted_set: HashSet<Vec<usize>> = HashSet::new();
    accepted_set.insert(first_edges);
    let mut candidates: BinaryHeap<Candidate> = BinaryHeap::new();
    let mut candidate_set: HashSet<Vec<usize>> = HashSet::new();

    while accepted.len() < k {
        let previous = accepted[accepted.len() - 1].clone();
        let mut root_nodes: Vec<usize> = Vec::with_capacity(previous.len() + 1);
        root_nodes.push(source);
        for &edge_index in &previous {
            let Some(edge) = graph.edges.get(edge_index) else {
                break;
            };
            let Some(next_node) = graph.location_index(&edge.to) else {
                break;
            };
            root_nodes.push(next_node);
        }
        if root_nodes.len() != previous.len() + 1 {
            break;
        }

        for spur_index in 0..previous.len() {
            let spur_node = root_nodes[spur_index];
            let root_edges = &previous[..spur_index];
            let mut banned_edges: HashSet<usize> = HashSet::new();
            for path in &accepted {
                if path.len() > spur_index && &path[..spur_index] == root_edges {
                    banned_edges.insert(path[spur_index]);
                }
            }
            let mut banned_nodes = vec![false; count];
            for &node in &root_nodes[..spur_index] {
                banned_nodes[node] = true;
            }
            let Some((spur_cost, spur_edges)) =
                dijkstra(graph, spur_node, target, &banned_nodes, &banned_edges)
            else {
                continue;
            };
            let mut total_edges = Vec::with_capacity(spur_index + spur_edges.len());
            total_edges.extend_from_slice(root_edges);
            total_edges.extend_from_slice(&spur_edges);
            if accepted_set.contains(&total_edges) || candidate_set.contains(&total_edges) {
                continue;
            }
            let cost = edges_cost(graph, root_edges) + spur_cost;
            let path_ids: Vec<PathId> = total_edges
                .iter()
                .filter_map(|&edge_index| graph.edges.get(edge_index))
                .map(|edge| edge.path_id.clone())
                .collect();
            candidate_set.insert(total_edges.clone());
            candidates.push(Candidate {
                cost,
                path_ids,
                edges: total_edges,
            });
        }

        let Some(next) = candidates.pop() else {
            break;
        };
        candidate_set.remove(&next.edges);
        if accepted_set.contains(&next.edges) {
            continue;
        }
        accepted_set.insert(next.edges.clone());
        accepted.push(next.edges);
    }

    Ok(accepted
        .iter()
        .map(|edges| build_route(graph, from, to, edges))
        .collect())
}

/// До `MAX_ROUTE_ALTERNATIVES` (5) кратчайших простых маршрутов от `from` до `to`.
pub fn alternative_routes(
    graph: &RouteGraph,
    from: &LocationId,
    to: &LocationId,
) -> Result<Vec<Route>, RouteError> {
    k_shortest_routes(graph, from, to, MAX_ROUTE_ALTERNATIVES)
}
