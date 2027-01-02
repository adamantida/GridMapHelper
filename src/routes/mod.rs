//! Обобщённый граф узлов маршрутов, альтернативные маршруты и матрица минимальных затрат.
//!
//! Чистые алгоритмы над `Project`/`Path` (без `egui` и файлового I/O).

pub mod alternatives;
pub mod graph;
pub mod matrix;

pub use alternatives::{
    Route, RouteError, RouteLeg, alternative_routes, k_shortest_routes, shortest_route,
};
pub use graph::{RouteEdge, RouteGraph, RouteNodeId};
pub use matrix::{CostMatrix, floyd_warshall};

#[cfg(test)]
mod tests;
