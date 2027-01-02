//! Альтернативные простые маршруты: Дейкстра и алгоритм Йена.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet};

use crate::model::{LocationId, MAX_ROUTE_ALTERNATIVES, PathId};

use super::graph::{RouteGraph, RouteNodeId};

/// Шаг маршрута — одно ребро-путь между узлами.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteLeg {
    /// Путь, по которому идёт переход.
    pub path_id: PathId,
    /// Узел, из которого выходит переход.
    pub from: RouteNodeId,
    /// Узел, в который приходит переход.
    pub to: RouteNodeId,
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
    /// Узел-источник.
    pub from: RouteNodeId,
    /// Узел-назначение.
    pub to: RouteNodeId,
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
    /// Узел-источник отсутствует в графе.
    UnknownSource(RouteNodeId),
    /// Узел-назначение отсутствует в графе.
    UnknownTarget(RouteNodeId),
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
                write!(formatter, "Источник маршрута «{id}» не найден")
            }
            RouteError::UnknownTarget(id) => {
                write!(formatter, "Назначение маршрута «{id}» не найдено")
            }
            RouteError::TooManyAlternatives { requested, max } => write!(
                formatter,
                "Запрошено маршрутов: {requested}, допустимо не более {max}"
            ),
        }
    }
}

impl std::error::Error for RouteError {}

#[derive(Clone, Copy)]
struct HeapEntry {
    cost: f64,
    node: usize,
}

impl PartialEq for HeapEntry {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for HeapEntry {}

impl Ord for HeapEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        // Обратный порядок: меньшая стоимость имеет больший приоритет в BinaryHeap.
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| other.node.cmp(&self.node))
    }
}

impl PartialOrd for HeapEntry {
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
    let count = graph.nodes.len();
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
    let mut dist = vec![f64::INFINITY; count];
    dist[source] = 0.0;
    let mut heap: BinaryHeap<HeapEntry> = BinaryHeap::new();
    heap.push(HeapEntry {
        cost: 0.0,
        node: source,
    });
    while let Some(entry) = heap.pop() {
        if entry.cost != dist[entry.node] {
            continue;
        }
        for &edge_index in graph.outgoing_indices(entry.node) {
            if banned_edges.contains(&edge_index) {
                continue;
            }
            let Some(next_node) = graph.edge_target(edge_index) else {
                continue;
            };
            if banned_nodes.get(next_node).copied().unwrap_or(false) {
                continue;
            }
            let Some(edge) = graph.edges.get(edge_index) else {
                continue;
            };
            let next_cost = entry.cost + f64::from(edge.hours);
            if next_cost.is_finite() && next_cost < dist[next_node] {
                dist[next_node] = next_cost;
                heap.push(HeapEntry {
                    cost: next_cost,
                    node: next_node,
                });
            }
        }
    }
    let total = dist[target];
    if !total.is_finite() {
        return None;
    }

    // Обратная достижимость по «тугим» рёбрам кратчайших путей: dist[u] + w == dist[v].
    let mut can_reach = vec![false; count];
    can_reach[target] = true;
    let mut stack = vec![target];
    while let Some(node) = stack.pop() {
        for &edge_index in graph.incoming_indices(node) {
            if banned_edges.contains(&edge_index) {
                continue;
            }
            let Some(previous_node) = graph.edge_source(edge_index) else {
                continue;
            };
            if can_reach[previous_node] || banned_nodes.get(previous_node).copied().unwrap_or(false)
            {
                continue;
            }
            let Some(edge) = graph.edges.get(edge_index) else {
                continue;
            };
            let previous_cost = dist[previous_node];
            if previous_cost.is_finite() && previous_cost + f64::from(edge.hours) == dist[node] {
                can_reach[previous_node] = true;
                stack.push(previous_node);
            }
        }
    }
    if !can_reach[source] {
        return None;
    }

    // Жадное восстановление лексикографически наименьшей последовательности PathId.
    let mut edges = Vec::new();
    let mut current = source;
    while current != target {
        let mut chosen: Option<usize> = None;
        for &edge_index in graph.outgoing_indices(current) {
            if banned_edges.contains(&edge_index) {
                continue;
            }
            let Some(next_node) = graph.edge_target(edge_index) else {
                continue;
            };
            if banned_nodes.get(next_node).copied().unwrap_or(false) || !can_reach[next_node] {
                continue;
            }
            let Some(edge) = graph.edges.get(edge_index) else {
                continue;
            };
            if dist[current] + f64::from(edge.hours) != dist[next_node] {
                continue;
            }
            let better = match chosen {
                None => true,
                Some(best_index) => graph
                    .edges
                    .get(best_index)
                    .is_none_or(|best_edge| edge.path_id.as_str() < best_edge.path_id.as_str()),
            };
            if better {
                chosen = Some(edge_index);
            }
        }
        let edge_index = chosen?;
        edges.push(edge_index);
        current = graph.edge_target(edge_index)?;
        if edges.len() > count {
            return None;
        }
    }
    Some((total, edges))
}

fn build_route(graph: &RouteGraph, from: &RouteNodeId, to: &RouteNodeId, edges: &[usize]) -> Route {
    let mut legs = Vec::with_capacity(edges.len());
    let mut total_hours = 0.0f32;
    for &edge_index in edges {
        let Some(edge) = graph.edges.get(edge_index) else {
            continue;
        };
        total_hours += edge.hours;
        legs.push(RouteLeg {
            path_id: edge.path_id.clone(),
            from: edge.from.clone(),
            to: edge.to.clone(),
            from_location: edge.from_location.clone(),
            to_location: edge.to_location.clone(),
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

/// Кратчайший маршрут между узлами (Дейкстра).
///
/// Возвращает `None`, если узел отсутствует в графе, маршрут недостижим или
/// `from == to` (перемещение не требуется; для расчёта списка используйте
/// [`k_shortest_routes`], которая вернёт пустой список).
pub fn shortest_route(graph: &RouteGraph, from: &RouteNodeId, to: &RouteNodeId) -> Option<Route> {
    let source = graph.node_index(from)?;
    let target = graph.node_index(to)?;
    if source == target {
        return None;
    }
    let banned_nodes = vec![false; graph.nodes.len()];
    let banned_edges = HashSet::new();
    let (_, edges) = dijkstra(graph, source, target, &banned_nodes, &banned_edges)?;
    Some(build_route(graph, from, to, &edges))
}

/// До `k` кратчайших простых маршрутов между узлами `from` и `to` (Дейкстра + Йен).
///
/// `k` не может превышать `MAX_ROUTE_ALTERNATIVES = 5` (иначе
/// [`RouteError::TooManyAlternatives`]). Неизвестные узлы дают
/// [`RouteError::UnknownSource`]/[`RouteError::UnknownTarget`]. Недостижимость,
/// `from == to` и `k == 0` дают `Ok(Vec::new())`.
///
/// Маршруты упорядочены по суммарной стоимости, при равенстве — лексикографически
/// по последовательности `PathId`. Параллельные рёбра считаются разными маршрутами;
/// дубликатов последовательностей рёбер в результате нет.
pub fn k_shortest_routes(
    graph: &RouteGraph,
    from: &RouteNodeId,
    to: &RouteNodeId,
    k: usize,
) -> Result<Vec<Route>, RouteError> {
    let Some(source) = graph.node_index(from) else {
        return Err(RouteError::UnknownSource(from.clone()));
    };
    let Some(target) = graph.node_index(to) else {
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
    let count = graph.nodes.len();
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
            let Some(next_node) = graph.edge_target(edge_index) else {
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
    from: &RouteNodeId,
    to: &RouteNodeId,
) -> Result<Vec<Route>, RouteError> {
    k_shortest_routes(graph, from, to, MAX_ROUTE_ALTERNATIVES)
}
