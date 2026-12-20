//! Ориентированный мультиграф локаций, построенный из `Project`.

use std::collections::HashMap;

use crate::model::{AnchorId, LocationId, PathId, Project};

/// Ребро графа маршрутов: один `Path` между локациями.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteEdge {
    /// Идентификатор пути, породившего ребро.
    pub path_id: PathId,
    /// Локация-источник (владелец якоря `from`).
    pub from: LocationId,
    /// Локация-назначение (владелец якоря `to`).
    pub to: LocationId,
    /// Время в пути, часы (`Path.travel_hours`).
    pub hours: f32,
}

/// Мультиграф локаций (ориентированный; двунаправленные пути дают два ребра).
///
/// Вершины — все локации проекта в порядке `project.locations`. Рёбра — пути в
/// порядке `project.paths`: параллельные пути дают параллельные рёбра, петли
/// (оба якоря на одной локации), пути с несуществующими якорями и рёбра с
/// неконечным или неположительным `travel_hours` игнорируются. Для пути с
/// `bidirectional` сразу после прямого ребра добавляется обратное с теми же
/// `path_id` и часами.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteGraph {
    /// Идентификаторы локаций в порядке проекта.
    pub locations: Vec<LocationId>,
    /// Рёбра в порядке путей проекта.
    pub edges: Vec<RouteEdge>,
    adjacency: Vec<Vec<usize>>,
    incoming: Vec<Vec<usize>>,
    edge_sources: Vec<usize>,
    edge_targets: Vec<usize>,
}

impl RouteGraph {
    /// Строит граф из проекта, используя `Path.travel_hours` и существующие ID.
    pub fn from_project(project: &Project) -> Self {
        let locations: Vec<LocationId> = project
            .locations
            .iter()
            .map(|location| location.id.clone())
            .collect();
        let mut anchor_owner: HashMap<&AnchorId, usize> = HashMap::new();
        for (index, location) in project.locations.iter().enumerate() {
            for anchor in &location.anchors {
                anchor_owner.entry(&anchor.id).or_insert(index);
            }
        }
        let mut edges: Vec<RouteEdge> = Vec::new();
        let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); locations.len()];
        let mut incoming: Vec<Vec<usize>> = vec![Vec::new(); locations.len()];
        let mut edge_sources: Vec<usize> = Vec::new();
        let mut edge_targets: Vec<usize> = Vec::new();
        for path in &project.paths {
            let Some(&from_index) = anchor_owner.get(&path.from) else {
                continue;
            };
            let Some(&to_index) = anchor_owner.get(&path.to) else {
                continue;
            };
            if from_index == to_index {
                continue;
            }
            if !path.travel_hours.is_finite() || path.travel_hours <= 0.0 {
                continue;
            }
            let edge_index = edges.len();
            edges.push(RouteEdge {
                path_id: path.id.clone(),
                from: project.locations[from_index].id.clone(),
                to: project.locations[to_index].id.clone(),
                hours: path.travel_hours,
            });
            adjacency[from_index].push(edge_index);
            incoming[to_index].push(edge_index);
            edge_sources.push(from_index);
            edge_targets.push(to_index);
            if path.bidirectional {
                let reverse_index = edges.len();
                edges.push(RouteEdge {
                    path_id: path.id.clone(),
                    from: project.locations[to_index].id.clone(),
                    to: project.locations[from_index].id.clone(),
                    hours: path.travel_hours,
                });
                adjacency[to_index].push(reverse_index);
                incoming[from_index].push(reverse_index);
                edge_sources.push(to_index);
                edge_targets.push(from_index);
            }
        }
        Self {
            locations,
            edges,
            adjacency,
            incoming,
            edge_sources,
            edge_targets,
        }
    }

    /// Индекс локации в графе (порядок `project.locations`).
    pub fn location_index(&self, location: &LocationId) -> Option<usize> {
        self.locations
            .iter()
            .position(|candidate| candidate == location)
    }

    /// Индексы рёбер, исходящих из вершины с индексом `node_index`.
    pub(crate) fn outgoing_indices(&self, node_index: usize) -> &[usize] {
        self.adjacency
            .get(node_index)
            .map_or(&[], |indices| indices.as_slice())
    }

    /// Индексы рёбер, входящих в вершину с индексом `node_index`.
    pub(crate) fn incoming_indices(&self, node_index: usize) -> &[usize] {
        self.incoming
            .get(node_index)
            .map_or(&[], |indices| indices.as_slice())
    }

    /// Индекс вершины-источника ребра (без поиска по `LocationId`).
    pub(crate) fn edge_source(&self, edge_index: usize) -> Option<usize> {
        self.edge_sources.get(edge_index).copied()
    }

    /// Индекс вершины-назначения ребра (без поиска по `LocationId`).
    pub(crate) fn edge_target(&self, edge_index: usize) -> Option<usize> {
        self.edge_targets.get(edge_index).copied()
    }

    /// Исходящие рёбра локации (в порядке путей проекта).
    pub fn outgoing_edges(&self, location: &LocationId) -> Vec<&RouteEdge> {
        let Some(index) = self.location_index(location) else {
            return Vec::new();
        };
        self.outgoing_indices(index)
            .iter()
            .filter_map(|&edge_index| self.edges.get(edge_index))
            .collect()
    }
}
