//! Камера, геометрия путей, обход препятствий, подписи и hit-test.
//!
//! Чистые математические функции над типами `crate::model` в мировых координатах
//! (без `egui`, файлового I/O и состояния приложения).

pub mod base;
pub mod camera;
pub mod hit_test;
pub mod labels;
pub mod path;

pub use base::*;
pub use camera::*;
pub use hit_test::*;
pub use labels::*;
pub use path::*;

#[cfg(test)]
mod tests;
