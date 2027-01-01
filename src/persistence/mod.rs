//! Чтение, запись и валидация файлов `.gridmap` v1.

pub mod error;
pub mod project_file;
pub mod validation;

pub use error::LoadError;
pub use project_file::{
    AnchorDto, FORMAT_ID, FORMAT_VERSION, LoadedProject, NodeDto, NoteDto, ProjectDto, ProjectFile,
    RoadDto, read_project_file, write_file_atomic, write_project_file,
};
pub use validation::validate_project_file;

#[cfg(test)]
mod tests;
