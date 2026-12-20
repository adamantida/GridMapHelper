//! Заметки Мастера и их привязка к локациям.

use serde::{Deserialize, Serialize};

use super::ids::{GroupId, LocationId, NoteId};
use super::limits::DEFAULT_BLOCK_Z;

/// Текстовая заметка на полотне.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: NoteId,
    pub x: f32,
    pub y: f32,
    pub tone: NoteTone,
    pub title: String,
    pub text: String,
    #[serde(default = "default_block_z")]
    pub z_index: i32,
    #[serde(default)]
    pub group_id: Option<GroupId>,
    #[serde(default)]
    pub attachment: Option<NoteAttachment>,
}

/// Тон заметки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteTone {
    #[default]
    Parchment,
    Ink,
    Wine,
}

/// Привязка заметки к локации: положение её левого верхнего угла
/// в нормализованных координатах относительно картинки.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteAttachment {
    pub location_id: LocationId,
    pub u: f32,
    pub v: f32,
}

fn default_block_z() -> i32 {
    DEFAULT_BLOCK_Z
}
