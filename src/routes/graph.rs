//! Ориентированный мультиграф узлов маршрутов, построенный из `Project`.

use std::collections::HashMap;
use std::fmt;

use crate::model::{AnchorId, LocationId, PathId, Project};

/// Идентификатор узла графа маршрутов: локация или конкретная точка привязки.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RouteNodeId {
    /// Узел — локация целиком (агрегированный режим «Локации»).
    Location(LocationId),
    /// Узел — точка привязки (режим «Точки»).
    Anchor(AnchorId),
}

impl RouteNodeId {
    /// Узел-локация.
    pub fn location(id: LocationId) -> Self {
        Self::Location(id)
    }

    /// Узел-точка привязки.
    pub fn anchor(id: AnchorId) -> Self {
        Self::Anchor(id)
    }

    /// Идентификатор локации, если узел — локация.
    pub fn as_location(&self) -> Option<&LocationId> {
        match self {
            Self::Location(id) => Some(id),
            Self::Anchor(_) => None,
        }
    }

    /// Идентификатор точки привязки, если узел — точка.
    pub fn as_anchor(&self) -> Option<&AnchorId> {
        match self {
            Self::Anchor(id) => Some(id),
            Self::Location(_) => None,
        }
    }
}

impl From<LocationId> for RouteNodeId {
    fn from(id: LocationId) -> Self {
        Self::Location(id)
    }
}

impl From<AnchorId> for RouteNodeId {
    fn from(id: AnchorId) -> Self {
        Self::Anchor(id)
    }
}

impl fmt::Display for RouteNodeId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Location(id) => formatter.write_str(id.as_str()),
            Self::Anchor(id) => formatter.write_str(id.as_str()),
        }
    }
}

/// Ребро графа маршрутов: один `Path` между узлами.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteEdge {
    /// Идентификатор пути, породившего ребро.
    pub path_id: PathId,
    /// Узел-источник ребра.
    pub from: RouteNodeId,
    /// Узел-назначение ребра.
    pub to: RouteNodeId,
    /// Локация-источник (владелец якоря `from`).
    pub from_location: LocationId,
    /// Локация-назначение (владелец якоря `to`).
    pub to_location: LocationId,
    /// Время в пути, часы (`Path.travel_hours`).
    pub hours: f32,
}

/// Обобщённый ориентированный мультиграф маршрутов (узлы-локации или узлы-якоря).
///
/// `from_project` строит граф локаций: вершины — все локации проекта в порядке
/// `project.locations`, рёбра — пути между разными локациями. `from_project_points`
/// строит граф точек: вершины — все якоря проекта в порядке локаций/якорей, рёбра —
/// пути между существующими якорями, включая пути между разными якорями одной
/// локации. В обоих режимах параллельные пути дают параллельные рёбра, петли
/// (`from == to` / один и тот же узел), пути с несуществующими якорями и рёбра с
/// неконечным или неположительным `travel_hours` игнорируются. Для пути с
/// `bidirectional` сразу после прямого ребра добавляется обратное с теми же
/// `path_id` и часами.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteGraph {
    /// Узлы графа в детерминированном порядке (локации проекта или все якоря).
    pub nodes: Vec<RouteNodeId>,
    /// Рёбра в порядке путей проекта.
    pub edges: Vec<RouteEdge>,
    adjacency: Vec<Vec<usize>>,
    incoming: Vec<Vec<usize>>,
    edge_sources: Vec<usize>,
    edge_targets: Vec<usize>,
}

struct GraphBuilder {
    nodes: Vec<RouteNodeId>,
    edges: Vec<RouteEdge>,
    adjacency: Vec<Vec<usize>>,
    incoming: Vec<Vec<usize>>,
    edge_sources: Vec<usize>,
    edge_targets: Vec<usize>,
}

impl GraphBuilder {
    fn new(nodes: Vec<RouteNodeId>) -> Self {
        let count = nodes.len();
        Self {
            nodes,
            edges: Vec::new(),
            adjacency: vec![Vec::new(); count],
            incoming: vec![Vec::new(); count],
            edge_sources: Vec::new(),
            edge_targets: Vec::new(),
        }
    }

    fn push_edge(&mut self, source: usize, target: usize, edge: RouteEdge) {
        let index = self.edges.len();
        self.adjacency[source].push(index);
        self.incoming[target].push(index);
        self.edge_sources.push(source);
        self.edge_targets.push(target);
        self.edges.push(edge);
    }

    fn finish(self) -> RouteGraph {
        RouteGraph {
            nodes: self.nodes,
            edges: self.edges,
            adjacency: self.adjacency,
            incoming: self.incoming,
            edge_sources: self.edge_sources,
            edge_targets: self.edge_targets,
        }
    }
}

fn valid_hours(hours: f32) -> bool {
    hours.is_finite() && hours > 0.0
}

impl RouteGraph {
    /// Строит граф локаций из проекта, используя `Path.travel_hours` и существующие ID.
    ///
    /// Петли (оба якоря на одной локации), пути с отсутствующими якорями и
    /// невалидными часами пропускаются.
    pub fn from_project(project: &Project) -> Self {
        let nodes: Vec<RouteNodeId> = project
            .locations
            .iter()
            .map(|location| RouteNodeId::Location(location.id.clone()))
            .collect();
        let mut anchor_owner: HashMap<&AnchorId, usize> = HashMap::new();
        for (index, location) in project.locations.iter().enumerate() {
            for anchor in &location.anchors {
                anchor_owner.entry(&anchor.id).or_insert(index);
            }
        }
        let mut builder = GraphBuilder::new(nodes);
        for path in &project.paths {
            let Some(&from_index) = anchor_owner.get(&path.from) else {
                continue;
            };
            let Some(&to_index) = anchor_owner.get(&path.to) else {
                continue;
            };
            if from_index == to_index || !valid_hours(path.travel_hours) {
                continue;
            }
            let from_location = project.locations[from_index].id.clone();
            let to_location = project.locations[to_index].id.clone();
            builder.push_edge(
                from_index,
                to_index,
                RouteEdge {
                    path_id: path.id.clone(),
                    from: RouteNodeId::Location(from_location.clone()),
                    to: RouteNodeId::Location(to_location.clone()),
                    from_location: from_location.clone(),
                    to_location: to_location.clone(),
                    hours: path.travel_hours,
                },
            );
            if path.bidirectional {
                builder.push_edge(
                    to_index,
                    from_index,
                    RouteEdge {
                        path_id: path.id.clone(),
                        from: RouteNodeId::Location(to_location.clone()),
                        to: RouteNodeId::Location(from_location.clone()),
                        from_location: to_location,
                        to_location: from_location,
                        hours: path.travel_hours,
                    },
                );
            }
        }
        builder.finish()
    }

    /// Строит граф точек из проекта: узлы — все якоря в порядке локаций/якорей.
    ///
    /// Рёбра — пути между существующими якорями; пути между двумя разными якорями
    /// одной локации учитываются. Петли (`from == to`), отсутствующие якоря и
    /// невалидные часы пропускаются, параллельные рёбра и `bidirectional` сохраняются.
    pub fn from_project_points(project: &Project) -> Self {
        let mut nodes: Vec<RouteNodeId> = Vec::new();
        let mut anchor_nodes: HashMap<&AnchorId, (usize, LocationId)> = HashMap::new();
        for location in &project.locations {
            for anchor in &location.anchors {
                let node_index = nodes.len();
                nodes.push(RouteNodeId::Anchor(anchor.id.clone()));
                anchor_nodes
                    .entry(&anchor.id)
                    .or_insert_with(|| (node_index, location.id.clone()));
            }
        }
        let mut builder = GraphBuilder::new(nodes);
        for path in &project.paths {
            let Some((from_index, from_location)) = anchor_nodes.get(&path.from) else {
                continue;
            };
            let Some((to_index, to_location)) = anchor_nodes.get(&path.to) else {
                continue;
            };
            if from_index == to_index || !valid_hours(path.travel_hours) {
                continue;
            }
            let from_index = *from_index;
            let to_index = *to_index;
            let from_location = from_location.clone();
            let to_location = to_location.clone();
            let from_node = RouteNodeId::Anchor(path.from.clone());
            let to_node = RouteNodeId::Anchor(path.to.clone());
            builder.push_edge(
                from_index,
                to_index,
                RouteEdge {
                    path_id: path.id.clone(),
                    from: from_node.clone(),
                    to: to_node.clone(),
                    from_location: from_location.clone(),
                    to_location: to_location.clone(),
                    hours: path.travel_hours,
                },
            );
            if path.bidirectional {
                builder.push_edge(
                    to_index,
                    from_index,
                    RouteEdge {
                        path_id: path.id.clone(),
                        from: to_node,
                        to: from_node,
                        from_location: to_location,
                        to_location: from_location,
                        hours: path.travel_hours,
                    },
                );
            }
        }
        builder.finish()
    }

    /// Индекс узла в графе (детерминированный порядок `nodes`).
    pub fn node_index(&self, node: &RouteNodeId) -> Option<usize> {
        self.nodes.iter().position(|candidate| candidate == node)
    }

    /// Индекс узла-локации в графе локаций.
    pub fn location_index(&self, location: &LocationId) -> Option<usize> {
        self.nodes
            .iter()
            .position(|candidate| matches!(candidate, RouteNodeId::Location(id) if id == location))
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

    /// Индекс вершины-источника ребра (без поиска по `RouteNodeId`).
    pub(crate) fn edge_source(&self, edge_index: usize) -> Option<usize> {
        self.edge_sources.get(edge_index).copied()
    }

    /// Индекс вершины-назначения ребра (без поиска по `RouteNodeId`).
    pub(crate) fn edge_target(&self, edge_index: usize) -> Option<usize> {
        self.edge_targets.get(edge_index).copied()
    }

    /// Исходящие рёбра узла (в порядке путей проекта).
    pub fn outgoing_edges(&self, node: &RouteNodeId) -> Vec<&RouteEdge> {
        let Some(index) = self.node_index(node) else {
            return Vec::new();
        };
        self.outgoing_indices(index)
            .iter()
            .filter_map(|&edge_index| self.edges.get(edge_index))
            .collect()
    }
}
