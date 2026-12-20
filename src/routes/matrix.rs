//! Матрица минимальных затрат между локациями (Флойд—Уоршелл).

use crate::model::{LocationId, Project};

use super::graph::RouteGraph;

/// Матрица минимальных времён в пути (часы) между локациями.
///
/// Строки и столбцы соответствуют `locations` в порядке `project.locations`.
/// Диагональ — `Some(0.0)`, недостижимые пары — `None`, направление учитывается.
#[derive(Debug, Clone, PartialEq)]
pub struct CostMatrix {
    /// Локации в порядке строк/столбцов.
    pub locations: Vec<LocationId>,
    /// `costs[i][j]` — минимальное время из локации `i` в локацию `j`, часы.
    pub costs: Vec<Vec<Option<f32>>>,
}

impl CostMatrix {
    /// Строит матрицу по проекту (через [`RouteGraph::from_project`]).
    pub fn from_project(project: &Project) -> Self {
        Self::from_graph(&RouteGraph::from_project(project))
    }

    /// Строит матрицу по готовому графу.
    pub fn from_graph(graph: &RouteGraph) -> Self {
        floyd_warshall(graph)
    }

    /// Минимальное время из `from` в `to`; `None`, если локация не найдена или путь недостижим.
    pub fn cost(&self, from: &LocationId, to: &LocationId) -> Option<f32> {
        let row = self.index_of(from)?;
        let column = self.index_of(to)?;
        self.cost_at(row, column)
    }

    /// Ячейка матрицы по индексам строки и столбца; `None` для выхода за границы или недостижимости.
    pub fn cost_at(&self, row: usize, column: usize) -> Option<f32> {
        self.costs.get(row)?.get(column).copied().flatten()
    }

    /// Индекс локации в матрице.
    pub fn index_of(&self, location: &LocationId) -> Option<usize> {
        self.locations
            .iter()
            .position(|candidate| candidate == location)
    }

    /// Число локаций (размер стороны матрицы).
    pub fn size(&self) -> usize {
        self.locations.len()
    }
}

/// Флойд—Уоршелл по графу локаций: ориентированная матрица минимальных времён.
///
/// Параллельные рёбра дают минимальный вес, петли не влияют на диагональ (`0`).
pub fn floyd_warshall(graph: &RouteGraph) -> CostMatrix {
    let count = graph.locations.len();
    let mut dist: Vec<Vec<Option<f64>>> = vec![vec![None; count]; count];
    for (index, row) in dist.iter_mut().enumerate() {
        row[index] = Some(0.0);
    }
    for edge in &graph.edges {
        let (Some(from), Some(to)) = (
            graph.location_index(&edge.from),
            graph.location_index(&edge.to),
        ) else {
            continue;
        };
        let weight = f64::from(edge.hours);
        if !weight.is_finite() || weight <= 0.0 {
            continue;
        }
        dist[from][to] = Some(match dist[from][to] {
            Some(current) => current.min(weight),
            None => weight,
        });
    }
    for intermediate in 0..count {
        for from in 0..count {
            let Some(first_leg) = dist[from][intermediate] else {
                continue;
            };
            for to in 0..count {
                let Some(second_leg) = dist[intermediate][to] else {
                    continue;
                };
                let candidate = first_leg + second_leg;
                if !candidate.is_finite() {
                    continue;
                }
                let improves = match dist[from][to] {
                    Some(current) => candidate < current,
                    None => true,
                };
                if improves {
                    dist[from][to] = Some(candidate);
                }
            }
        }
    }
    let costs = dist
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|value| value.map(|hours| hours as f32))
                .collect()
        })
        .collect();
    CostMatrix {
        locations: graph.locations.clone(),
        costs,
    }
}
