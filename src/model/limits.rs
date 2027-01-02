//! Лимиты и значения по умолчанию доменной модели и формата `.gridmap` v1.

/// `z_index` по умолчанию для локаций и заметок.
pub const DEFAULT_BLOCK_Z: i32 = 0;

/// `z_index` по умолчанию для путей (пути рисуются поверх блоков).
pub const DEFAULT_PATH_Z: i32 = 5;

/// Максимальное число точек-изгибов (`waypoints`) у пути.
pub const MAX_WAYPOINTS: usize = 8;

/// Максимальное число альтернативных маршрутов в калькуляторе.
pub const MAX_ROUTE_ALTERNATIVES: usize = 5;

/// Время в пути по умолчанию, если `travelHours` не задан и не разобран из `duration`.
pub const DEFAULT_TRAVEL_HOURS: f32 = 24.0;

/// Максимальная длина имени группы в символах.
pub const MAX_GROUP_NAME_CHARS: usize = 60;

/// Минимальное значение `PathWaypoint.along`.
pub const MIN_WAYPOINT_ALONG: f32 = -1.0;

/// Максимальное значение `PathWaypoint.along`.
pub const MAX_WAYPOINT_ALONG: f32 = 2.0;

/// Минимальное значение `PathWaypoint.across`.
pub const MIN_WAYPOINT_ACROSS: f32 = -2.0;

/// Максимальное значение `PathWaypoint.across`.
pub const MAX_WAYPOINT_ACROSS: f32 = 2.0;

/// Минимальное значение `NoteAttachment.u` и `NoteAttachment.v`.
pub const MIN_ATTACH: f32 = -2.0;

/// Максимальное значение `NoteAttachment.u` и `NoteAttachment.v`.
pub const MAX_ATTACH: f32 = 3.0;

/// Минимальный индивидуальный радиус маркера точки привязки в мировых px.
pub const MIN_ANCHOR_SIZE: f32 = 4.0;

/// Максимальный индивидуальный радиус маркера точки привязки в мировых px.
pub const MAX_ANCHOR_SIZE: f32 = 32.0;

/// Максимальный размер файла изображения в байтах (40 МБ).
pub const MAX_IMAGE_BYTES: usize = 40 * 1024 * 1024;

/// Максимальное число локаций в атласе.
pub const MAX_LOCATIONS: usize = 500;

/// Максимальное число точек привязки у одной локации.
pub const MAX_ANCHORS_PER_LOCATION: usize = 64;

/// Максимальное число путей в атласе.
pub const MAX_PATHS: usize = 2000;

/// Максимальное число заметок в атласе.
pub const MAX_NOTES: usize = 1000;

/// Ширина заметки по умолчанию в мировых px (как в макете).
pub const NOTE_DEFAULT_WIDTH: f32 = 236.0;

/// Горизонтальный отступ текста заметки от края карточки (слева и справа), мировые px.
pub const NOTE_PAD_X: f32 = 14.0;

/// Минимальная ширина заметки при ресайзе в мировых px.
pub const MIN_NOTE_WIDTH: f32 = 160.0;

/// Максимальная ширина заметки при ресайзе в мировых px.
pub const MAX_NOTE_WIDTH: f32 = 560.0;

/// Минимальная высота заметки при ресайзе в мировых px.
pub const MIN_NOTE_HEIGHT: f32 = 96.0;

/// Максимальная явная высота заметки в мировых px.
pub const MAX_NOTE_HEIGHT: f32 = 900.0;

/// Максимальное число групп в атласе.
pub const MAX_GROUPS: usize = 256;

/// Максимальная длина идентификатора в символах.
pub const MAX_ID_CHARS: usize = 128;

/// Максимальная длина названия (заголовка, имени, длительности) в символах.
pub const MAX_TITLE_CHARS: usize = 200;

/// Максимальная длина описания или текста заметки в символах.
pub const MAX_TEXT_CHARS: usize = 20_000;

/// Минимальная ширина локации в мире (формат `.gridmap`).
pub const LOCATION_WIDTH_MIN: f32 = 1.0;

/// Максимальная ширина локации в мире (формат `.gridmap`).
pub const LOCATION_WIDTH_MAX: f32 = 100_000.0;

/// Минимальное соотношение сторон локации `width / height` (формат `.gridmap`).
///
/// Допускает очень узкие изображения (например 10×2000 → 0.005), но отсекает
/// вырожденные значения, при которых высота `width / aspect` перестаёт быть
/// конечной.
pub const LOCATION_ASPECT_MIN: f32 = 0.000001;

/// Максимальное соотношение сторон локации `width / height` (формат `.gridmap`).
///
/// При `width >= LOCATION_WIDTH_MIN` высота `width / aspect >= 1e-6` остаётся
/// конечной; ограничение отсекает только вырожденные/переполняющие значения.
pub const LOCATION_ASPECT_MAX: f32 = 1_000_000.0;
