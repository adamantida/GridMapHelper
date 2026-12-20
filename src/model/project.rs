//! Атлас (проект) и параметры камеры.

use serde::{Deserialize, Serialize};

use super::group::Group;
use super::location::Location;
use super::note::Note;
use super::path::Path;

/// Сохранённый атлас Мастера.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub title: String,
    pub locations: Vec<Location>,
    pub paths: Vec<Path>,
    pub notes: Vec<Note>,
    #[serde(default)]
    pub groups: Vec<Group>,
}

/// Позиция и масштаб камеры.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}
