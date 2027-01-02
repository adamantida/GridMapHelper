//! Общие билдеры интеграционных тестов геометрии и маршрутов.
//!
//! Модуль подключается только интеграционными тестами (`tests/path_geometry.rs`,
//! `tests/routes.rs`); unit-тесты в `src/**/tests.rs` держат свои минимальные хелперы.

#![allow(dead_code)]

use gridmap_helper::model::*;

/// Допуск сравнения координат и расстояний в интеграционных тестах.
pub const EPS: f32 = 1.0e-3;

/// Сравнивает два числа с допуском и понятным сообщением при расхождении.
pub fn assert_close(actual: f32, expected: f32, eps: f32, context: &str) {
    assert!(
        (actual - expected).abs() <= eps,
        "{context}: expected {expected}, got {actual} (tolerance {eps})"
    );
}

/// Точка привязки стандартного размера (`size: None`) с заданными координатами.
pub fn anchor(id: &str, u: f32, v: f32) -> Anchor {
    anchor_with_size(id, u, v, None)
}

/// Точка привязки с индивидуальным радиусом маркера (`size` в мировых px).
pub fn anchor_with_size(id: &str, u: f32, v: f32, size: Option<f32>) -> Anchor {
    Anchor {
        id: AnchorId::from(id),
        name: id.to_owned(),
        u,
        v,
        size,
    }
}

/// Привязка заметки к локации (нормализованные координаты `u`, `v`).
pub fn attachment_location(location_id: &str, u: f32, v: f32) -> NoteAttachment {
    NoteAttachment::Location {
        location_id: LocationId::from(location_id),
        u,
        v,
    }
}

/// Привязка заметки к точке (мировой offset от якоря).
pub fn attachment_anchor(anchor_id: &str, offset_x: f32, offset_y: f32) -> NoteAttachment {
    NoteAttachment::Anchor {
        anchor_id: AnchorId::from(anchor_id),
        offset_x,
        offset_y,
    }
}

/// Привязка-ссылка заметки к пути.
pub fn attachment_path(path_id: &str) -> NoteAttachment {
    NoteAttachment::Path {
        path_id: PathId::from(path_id),
    }
}

/// Привязка-ссылка заметки к группе.
pub fn attachment_group(group_id: &str) -> NoteAttachment {
    NoteAttachment::Group {
        group_id: GroupId::from(group_id),
    }
}

/// Локация с изображением `width × (width / aspect)` и заданными якорями.
pub fn location(
    id: &str,
    x: f32,
    y: f32,
    width: f32,
    aspect: f32,
    anchors: Vec<Anchor>,
) -> Location {
    Location {
        id: LocationId::from(id),
        title: id.to_owned(),
        description: String::new(),
        image: AssetId::from(format!("asset-{id}")),
        x,
        y,
        width,
        aspect,
        anchors,
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
        hidden: false,
        locked: false,
    }
}

/// Путь `Curved`/`Over` без изгиба и waypoints с заданным временем в часах.
pub fn path(id: &str, from: &str, to: &str, travel_hours: f32) -> Path {
    Path {
        id: PathId::from(id),
        from: AnchorId::from(from),
        to: AnchorId::from(to),
        name: id.to_owned(),
        duration: String::new(),
        travel_hours,
        kind: PathKind::Road,
        shape: PathShape::Curved,
        routing: PathRouting::Over,
        bidirectional: false,
        bend: 0.0,
        waypoints: Vec::new(),
        description: String::new(),
        z_index: DEFAULT_PATH_Z,
        hidden: false,
        locked: false,
    }
}

/// Заметка с заданным положением, заголовком и текстом.
pub fn note(id: &str, x: f32, y: f32, title: &str, text: &str) -> Note {
    Note {
        id: NoteId::from(id),
        x,
        y,
        width: NOTE_DEFAULT_WIDTH,
        height: None,
        tone: NoteTone::Parchment,
        title: title.to_owned(),
        text: text.to_owned(),
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
        attachment: None,
        hidden: false,
        locked: false,
    }
}

/// Группа верхнего уровня с заданным именем и цветом.
pub fn group(id: &str, name: &str, color: GroupColor) -> Group {
    Group {
        id: GroupId::from(id),
        name: name.to_owned(),
        color,
        parent_id: None,
        hidden: false,
        locked: false,
    }
}

/// Проект из готовых коллекций; группы в этих тестах не используются.
pub fn project(
    title: &str,
    locations: Vec<Location>,
    paths: Vec<Path>,
    notes: Vec<Note>,
) -> Project {
    Project {
        title: title.to_owned(),
        locations,
        paths,
        notes,
        groups: Vec::new(),
    }
}
