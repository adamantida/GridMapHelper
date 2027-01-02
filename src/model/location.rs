//! Локации и точки привязки.

use serde::{Deserialize, Serialize};

use super::ids::{AnchorId, AssetId, GroupId, LocationId};
use super::limits::DEFAULT_BLOCK_Z;

/// Локация атласа: изображение в рамке с названием, описанием и точками привязки.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub id: LocationId,
    pub title: String,
    pub description: String,
    pub image: AssetId,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub aspect: f32,
    pub anchors: Vec<Anchor>,
    #[serde(default = "default_block_z")]
    pub z_index: i32,
    #[serde(default)]
    pub group_id: Option<GroupId>,
    /// Объект скрыт (наследуется от группы).
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub hidden: bool,
    /// Объект заблокирован для изменений (наследуется от группы).
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub locked: bool,
}

/// Точка привязки на изображении в нормализованных координатах `(u, v)` из `[0, 1]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Anchor {
    pub id: AnchorId,
    pub name: String,
    pub u: f32,
    pub v: f32,
    /// Индивидуальный радиус маркера в мировых px; `None` — стандартный радиус темы.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
}

fn default_block_z() -> i32 {
    DEFAULT_BLOCK_Z
}
