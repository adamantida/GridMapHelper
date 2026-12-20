//! Канонический порядок слоёв (z-order) объектов атласа.

/// Вид объекта в порядке слоёв.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LayerKind {
    /// Локация (при равном `z_index` рисуется раньше заметок и путей).
    Location,
    /// Заметка.
    Note,
    /// Путь (при равном `z_index` рисуется поверх блоков).
    Path,
}

impl LayerKind {
    /// Ранг вида при равном `z_index`: локация 0, заметка 1, путь 2.
    pub const fn rank(self) -> u8 {
        match self {
            Self::Location => 0,
            Self::Note => 1,
            Self::Path => 2,
        }
    }
}

/// Канонический ключ сортировки слоёв: `(z_index, вид, индекс в массиве)`.
///
/// Меньший ключ рисуется раньше (ниже); при равных `z_index` и виде порядок
/// задаёт индекс в массиве проекта. Для hit-test используется обратный порядок
/// ключа (больший ключ — выше), для подписи пути — ключ пути-владельца с
/// дополнительным подрангом над его линией.
pub const fn layer_sort_key(z_index: i32, kind: LayerKind, index: usize) -> (i32, u8, usize) {
    (z_index, kind.rank(), index)
}
