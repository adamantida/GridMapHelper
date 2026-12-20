//! Группы блоков (локаций и заметок).

use serde::{Deserialize, Serialize};

use super::ids::GroupId;

/// Группа блоков атласа.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: GroupId,
    pub name: String,
    pub color: GroupColor,
}

/// Цвет группы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupColor {
    #[default]
    Gold,
    Mint,
    Rose,
    Sky,
    Violet,
    Slate,
}
