//! Заметки Мастера и их привязка к целям (локация, точка, путь, группа).

use serde::{Deserialize, Serialize};

use super::ids::{AnchorId, GroupId, LocationId, NoteId, PathId};
use super::limits::{DEFAULT_BLOCK_Z, NOTE_DEFAULT_WIDTH};
use super::project::Project;

/// Текстовая заметка на полотне.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: NoteId,
    pub x: f32,
    pub y: f32,
    /// Ширина заметки в мировых px.
    #[serde(default = "default_note_width")]
    pub width: f32,
    /// Явная высота заметки в мировых px; `None` — автоматическая по содержимому.
    #[serde(default)]
    pub height: Option<f32>,
    pub tone: NoteTone,
    pub title: String,
    pub text: String,
    #[serde(default = "default_block_z")]
    pub z_index: i32,
    #[serde(default)]
    pub group_id: Option<GroupId>,
    #[serde(default)]
    pub attachment: Option<NoteAttachment>,
    /// Заметка скрыта (наследуется от группы).
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub hidden: bool,
    /// Заметка заблокирована для изменений (наследуется от группы).
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub locked: bool,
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

/// Цель привязки заметки: локация, точка, путь или группа.
///
/// Для `Location` координаты `u`/`v` — нормализованные координаты левого
/// верхнего угла заметки относительно картинки; для `Anchor` — мировой offset
/// от якоря; `Path`/`Group` — ссылка без изменения позиции заметки.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum NoteAttachment {
    Location {
        location_id: LocationId,
        u: f32,
        v: f32,
    },
    Anchor {
        anchor_id: AnchorId,
        offset_x: f32,
        offset_y: f32,
    },
    Path {
        path_id: PathId,
    },
    Group {
        group_id: GroupId,
    },
}

/// Подпись цели заметки для подвала карточки и экспорта.
///
/// `Location` — название локации; `Anchor` — «Локация · Точка» (для точки с
/// пустым или пробельным именем — «Точка N», где N — 1-based индекс якоря в
/// его локации);
/// `Path` — «Путь · имя»; `Group` — «Группа · имя». Пустые названия
/// локаций/путей/групп заменяются на «Без названия», отсутствующая цель даёт
/// нейтральную подпись («Локация»/«Точка»/«Путь»/«Группа»).
#[must_use]
pub fn note_attachment_label(project: &Project, attachment: &NoteAttachment) -> String {
    match attachment {
        NoteAttachment::Location { location_id, .. } => project
            .locations
            .iter()
            .find(|location| &location.id == location_id)
            .map_or_else(
                || "Локация".to_owned(),
                |location| title_or_placeholder(&location.title),
            ),
        NoteAttachment::Anchor { anchor_id, .. } => {
            for location in &project.locations {
                if let Some((index, anchor)) = location
                    .anchors
                    .iter()
                    .enumerate()
                    .find(|(_, anchor)| &anchor.id == anchor_id)
                {
                    let location_title = title_or_placeholder(&location.title);
                    let anchor_title = if anchor.name.trim().is_empty() {
                        format!("Точка {}", index + 1)
                    } else {
                        anchor.name.clone()
                    };
                    return format!("{location_title} · {anchor_title}");
                }
            }
            "Точка".to_owned()
        }
        NoteAttachment::Path { path_id } => project
            .paths
            .iter()
            .find(|path| &path.id == path_id)
            .map_or_else(
                || "Путь".to_owned(),
                |path| format!("Путь · {}", title_or_placeholder(&path.name)),
            ),
        NoteAttachment::Group { group_id } => project
            .groups
            .iter()
            .find(|group| &group.id == group_id)
            .map_or_else(
                || "Группа".to_owned(),
                |group| format!("Группа · {}", title_or_placeholder(&group.name)),
            ),
    }
}

fn title_or_placeholder(title: &str) -> String {
    if title.is_empty() {
        "Без названия".to_owned()
    } else {
        title.to_owned()
    }
}

fn default_block_z() -> i32 {
    DEFAULT_BLOCK_Z
}

fn default_note_width() -> f32 {
    NOTE_DEFAULT_WIDTH
}
