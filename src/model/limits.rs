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
