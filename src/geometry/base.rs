//! Базовая геометрия: прямоугольники, якоря, кубическая кривая и наконечник.

use std::collections::HashMap;

use crate::model::{
    Anchor, AnchorId, Location, MAX_NOTE_HEIGHT, MAX_NOTE_WIDTH, MIN_NOTE_HEIGHT, MIN_NOTE_WIDTH,
    NOTE_DEFAULT_WIDTH, NOTE_PAD_X, Note, NoteAttachment, NoteId, Project, group_descendant_ids,
};

/// Отступ декоративной рамки локации от края изображения (мировые px).
pub const FRAME_PAD: f32 = 7.0;

/// Расстояние от кончика наконечника до целевого якоря (мировые px).
pub const ARROW_GAP: f32 = 14.0;

/// Изгиб стрелки по умолчанию (как в макете).
pub const DEFAULT_BEND: f32 = 0.16;

/// Максимальная величина изгиба в мировых px, задаваемая коэффициентом изгиба.
pub const ROAD_BEND_SCALE: f32 = 210.0;

/// Минимальный изгиб ползунка инспектора (макет: -60%).
pub const MIN_BEND: f32 = -0.6;

/// Максимальный изгиб ползунка инспектора (макет: +60%).
pub const MAX_BEND: f32 = 0.6;

/// Доля хорды, задающая положение первой контрольной точки кубической кривой.
pub const CUBIC_HANDLE_RATIO: f32 = 0.28;

/// Длина наконечника-подложки (как в макете).
pub const ARROW_CASING_LENGTH: f32 = 15.5;
/// Полуширина наконечника-подложки (как в макете).
pub const ARROW_CASING_HALF_WIDTH: f32 = 7.4;
/// Глубина выемки наконечника-подложки (доля длины).
pub const ARROW_CASING_NOTCH: f32 = 0.72;
/// Длина основного наконечника (как в макете).
pub const ARROW_CORE_LENGTH: f32 = 11.2;
/// Полуширина основного наконечника (как в макете).
pub const ARROW_CORE_HALF_WIDTH: f32 = 5.1;
/// Глубина выемки основного наконечника (доля длины).
pub const ARROW_CORE_NOTCH: f32 = 0.7;

/// Ширина заметки по умолчанию в мировых px (как в макете).
///
/// Совместимый алиас на [`crate::model::NOTE_DEFAULT_WIDTH`].
pub const NOTE_WIDTH: f32 = NOTE_DEFAULT_WIDTH;
/// Высота заметки без текста (заголовок, служебная строка и отступы).
///
/// Должна совпадать с `note_chrome_height()` в `src/canvas/layout.rs`
/// (12.0 + 17.625 + 2.0 + 8.0 + 1.0 + 7.0 + 12.6 + 10.0 = 70.225):
/// заголовок Inter SemiBold 12.5 × 1.25 + 2, служебная строка Mono 10.5 × 1.2.
///
/// Используется в `note_rect` и hit-test и должно быть согласовано с
/// `note_total_height`.
pub const NOTE_BASE_HEIGHT: f32 = 70.225;
/// Минимальная высота поля текста заметки.
pub const NOTE_MIN_TEXT_HEIGHT: f32 = 44.0;
/// Высота одной строки текста заметки.
pub const NOTE_TEXT_LINE_HEIGHT: f32 = 18.24;
/// Вертикальные отступы поля текста заметки.
pub const NOTE_TEXT_LINE_PADDING: f32 = 6.0;
/// Оценка числа символов в строке текста заметки.
pub const NOTE_TEXT_CHARS_PER_LINE: usize = 32;

/// Оценка высоты таблички с названием под изображением локации (мировые px).
pub const LOCATION_PLAQUE_HEIGHT: f32 = 84.0;

/// Порог нулевой длины для геометрических сравнений.
pub(crate) const EPSILON: f32 = 1.0e-4;

/// Прямоугольник в мировых координатах (левый верхний угол и размеры).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    /// Создаёт прямоугольник по левому верхнему углу и размерам.
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Создаёт прямоугольник по минимальному и максимальному углам.
    pub fn from_min_max(min: [f32; 2], max: [f32; 2]) -> Self {
        Self {
            x: min[0],
            y: min[1],
            width: max[0] - min[0],
            height: max[1] - min[1],
        }
    }

    /// Создаёт прямоугольник по центру и размерам.
    pub fn from_center(center: [f32; 2], size: [f32; 2]) -> Self {
        Self {
            x: center[0] - size[0] * 0.5,
            y: center[1] - size[1] * 0.5,
            width: size[0],
            height: size[1],
        }
    }

    /// Минимальный угол прямоугольника.
    pub fn min(&self) -> [f32; 2] {
        [self.x, self.y]
    }

    /// Максимальный угол прямоугольника.
    pub fn max(&self) -> [f32; 2] {
        [self.x + self.width, self.y + self.height]
    }

    /// Центр прямоугольника.
    pub fn center(&self) -> [f32; 2] {
        [self.x + self.width * 0.5, self.y + self.height * 0.5]
    }

    /// Правая граница прямоугольника.
    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    /// Нижняя граница прямоугольника.
    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    /// Расширяет прямоугольник на `amount` со всех сторон.
    pub fn inflate(&self, amount: f32) -> Self {
        Self {
            x: self.x - amount,
            y: self.y - amount,
            width: self.width + amount * 2.0,
            height: self.height + amount * 2.0,
        }
    }

    /// Объединяющая рамка двух прямоугольников.
    pub fn union(&self, other: &Rect) -> Rect {
        let min_x = self.x.min(other.x);
        let min_y = self.y.min(other.y);
        let max_x = self.right().max(other.right());
        let max_y = self.bottom().max(other.bottom());
        Rect::from_min_max([min_x, min_y], [max_x, max_y])
    }

    /// Проверяет попадание точки внутрь прямоугольника (включая границы).
    pub fn contains(&self, point: [f32; 2]) -> bool {
        point[0] >= self.x
            && point[0] <= self.right()
            && point[1] >= self.y
            && point[1] <= self.bottom()
    }

    /// Площадь пересечения с учётом зазора `margin` (как `rectOverlapArea` макета).
    pub fn overlap_area(&self, other: &Rect, margin: f32) -> f32 {
        let overlap_w = self.right().min(other.right()) - self.x.max(other.x) + margin * 2.0;
        let overlap_h = self.bottom().min(other.bottom()) - self.y.max(other.y) + margin * 2.0;
        if overlap_w > 0.0 && overlap_h > 0.0 {
            overlap_w * overlap_h
        } else {
            0.0
        }
    }

    /// Рамка, охватывающая набор точек; `None` для пустого набора.
    pub fn from_points(points: impl IntoIterator<Item = [f32; 2]>) -> Option<Rect> {
        let mut iter = points.into_iter();
        let first = iter.next()?;
        let mut min = first;
        let mut max = first;
        for point in iter {
            min[0] = min[0].min(point[0]);
            min[1] = min[1].min(point[1]);
            max[0] = max[0].max(point[0]);
            max[1] = max[1].max(point[1]);
        }
        Some(Rect::from_min_max(min, max))
    }
}

/// Сумма двух векторов.
pub(crate) fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

/// Разность двух векторов.
pub(crate) fn sub(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

/// Умножение вектора на скаляр.
pub(crate) fn scale(v: [f32; 2], factor: f32) -> [f32; 2] {
    [v[0] * factor, v[1] * factor]
}

/// Скалярное произведение.
pub(crate) fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

/// Векторное произведение (z-компонента).
pub(crate) fn cross(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

/// Длина вектора.
pub(crate) fn length(v: [f32; 2]) -> f32 {
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}

/// Евклидово расстояние между точками.
pub(crate) fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    length(sub(a, b))
}

/// Единичный вектор или `[0.0, 0.0]` для вырожденного/неконечного входа.
pub(crate) fn normalize_or_zero(v: [f32; 2]) -> [f32; 2] {
    let len = length(v);
    if len.is_finite() && len > 1.0e-9 {
        [v[0] / len, v[1] / len]
    } else {
        [0.0, 0.0]
    }
}

/// Линейная интерполяция точек.
pub(crate) fn lerp(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// Ограничивает изгиб диапазоном ползунка инспектора; неконечное значение заменяет на `DEFAULT_BEND`.
pub fn clamp_bend(bend: f32) -> f32 {
    if bend.is_finite() {
        bend.clamp(MIN_BEND, MAX_BEND)
    } else {
        DEFAULT_BEND
    }
}

/// Мировая позиция точки привязки: `(x + u*width, y + v*(width/aspect))`.
///
/// Нормализованные `(u, v)` не изменяются при перемещении и ресайзе локации.
pub fn anchor_world_pos(location: &Location, anchor: &Anchor) -> [f32; 2] {
    let height = location.width / location.aspect;
    [
        location.x + anchor.u * location.width,
        location.y + anchor.v * height,
    ]
}

/// Находит локацию и точку привязки по идентификатору точки.
pub fn find_anchor<'a>(
    project: &'a Project,
    anchor_id: &AnchorId,
) -> Option<(&'a Location, &'a Anchor)> {
    for location in &project.locations {
        if let Some(anchor) = location
            .anchors
            .iter()
            .find(|anchor| &anchor.id == anchor_id)
        {
            return Some((location, anchor));
        }
    }
    None
}

/// Мировая позиция точки привязки по её идентификатору.
pub fn anchor_world_pos_by_id(project: &Project, anchor_id: &AnchorId) -> Option<[f32; 2]> {
    let (location, anchor) = find_anchor(project, anchor_id)?;
    Some(anchor_world_pos(location, anchor))
}

/// Прямоугольник изображения локации (без рамки и таблички).
pub fn location_image_rect(location: &Location) -> Rect {
    Rect::new(
        location.x,
        location.y,
        location.width,
        location.width / location.aspect,
    )
}

/// Прямоугольник рамки локации: изображение плюс `FRAME_PAD` со всех сторон.
pub fn location_frame_rect(location: &Location) -> Rect {
    location_image_rect(location).inflate(FRAME_PAD)
}

/// Оценка полного прямоугольника карточки локации: рамка и табличка под изображением.
pub fn location_card_rect(location: &Location) -> Rect {
    let image = location_image_rect(location);
    Rect::new(
        image.x - FRAME_PAD,
        image.y - FRAME_PAD,
        image.width + FRAME_PAD * 2.0,
        image.height + FRAME_PAD + LOCATION_PLAQUE_HEIGHT,
    )
}

/// Центр ручки ресайза локации — правый нижний угол изображения.
pub fn resize_handle_center(location: &Location) -> [f32; 2] {
    let image = location_image_rect(location);
    [image.right(), image.bottom()]
}

/// Ширина заметки в мировых px: конечное значение в пределах
/// `[MIN_NOTE_WIDTH, MAX_NOTE_WIDTH]`, иначе `NOTE_DEFAULT_WIDTH`.
pub fn note_width(note: &Note) -> f32 {
    if note.width.is_finite() {
        note.width.clamp(MIN_NOTE_WIDTH, MAX_NOTE_WIDTH)
    } else {
        NOTE_DEFAULT_WIDTH
    }
}

/// Оценка высоты заметки с учётом её ширины, текста и явной высоты `note.height`.
///
/// Автоматическая (требуемая текстом) высота не обрезается сверху `MAX_NOTE_HEIGHT`:
/// верхняя граница применяется только к явной высоте пользователя.
pub fn note_height(note: &Note) -> f32 {
    let width = note_width(note);
    let usable = width - 2.0 * NOTE_PAD_X;
    let chars_per_line = ((usable / (NOTE_DEFAULT_WIDTH - 2.0 * NOTE_PAD_X))
        * NOTE_TEXT_CHARS_PER_LINE as f32)
        .floor()
        .max(1.0) as usize;
    let chars = note.text.chars().count();
    let lines = chars.div_ceil(chars_per_line);
    let text_height =
        (lines as f32 * NOTE_TEXT_LINE_HEIGHT + NOTE_TEXT_LINE_PADDING).max(NOTE_MIN_TEXT_HEIGHT);
    let required = NOTE_BASE_HEIGHT + text_height;
    let explicit = note
        .height
        .filter(|height| height.is_finite())
        .map(|height| height.clamp(MIN_NOTE_HEIGHT, MAX_NOTE_HEIGHT))
        .unwrap_or(0.0);
    required.max(explicit).max(MIN_NOTE_HEIGHT)
}

/// Оценка прямоугольника заметки в мировых координатах.
pub fn note_rect(note: &Note) -> Rect {
    Rect::new(note.x, note.y, note_width(note), note_height(note))
}

/// Прямоугольник заметки с измеренной высотой из `note_heights` (если она есть
/// и конечна), иначе — оценка [`note_rect`].
pub(crate) fn note_rect_measured(note: &Note, note_heights: Option<&HashMap<NoteId, f32>>) -> Rect {
    note_heights
        .and_then(|heights| heights.get(&note.id))
        .filter(|height| height.is_finite())
        .map_or_else(
            || note_rect(note),
            |height| Rect::new(note.x, note.y, note_width(note), *height),
        )
}

/// Мировая точка-цель заметки для линии-указателя.
///
/// `None`, если у заметки нет привязки или цель/якорь/путь не найдены. Для
/// скрытой цели точка всё равно вычисляется: решение о скрытии принимает canvas.
/// - `Location` — центр полной карточки локации ([`location_card_rect`]);
/// - `Anchor` — мировая позиция точки ([`anchor_world_pos`]);
/// - `Path` — середина геометрии пути ([`super::path::PathGeometry::midpoint`]);
/// - `Group` — центр объединённых прямоугольников участников поддерева группы
///   (локации — карточки, заметки — оценка [`note_rect`]).
pub fn note_link_target_point(project: &Project, note: &Note) -> Option<[f32; 2]> {
    match note.attachment.as_ref()? {
        NoteAttachment::Location { location_id, .. } => {
            let location = project
                .locations
                .iter()
                .find(|location| &location.id == location_id)?;
            Some(location_card_rect(location).center())
        }
        NoteAttachment::Anchor { anchor_id, .. } => {
            let (location, anchor) = find_anchor(project, anchor_id)?;
            Some(anchor_world_pos(location, anchor))
        }
        NoteAttachment::Path { path_id } => {
            let path = project.paths.iter().find(|path| &path.id == path_id)?;
            Some(super::path::path_geometry(project, path)?.midpoint())
        }
        NoteAttachment::Group { group_id } => {
            let group_ids = group_descendant_ids(project, group_id);
            if group_ids.is_empty() {
                return None;
            }
            let mut bounds: Option<Rect> = None;
            for location in &project.locations {
                if location
                    .group_id
                    .as_ref()
                    .is_some_and(|id| group_ids.contains(id))
                {
                    let rect = location_card_rect(location);
                    bounds = Some(bounds.map_or(rect, |current| current.union(&rect)));
                }
            }
            for other in &project.notes {
                if other
                    .group_id
                    .as_ref()
                    .is_some_and(|id| group_ids.contains(id))
                {
                    let rect = note_rect(other);
                    bounds = Some(bounds.map_or(rect, |current| current.union(&rect)));
                }
            }
            Some(bounds?.center())
        }
    }
}

/// Отрезок линии-указателя от границы прямоугольника заметки к точке-цели.
///
/// `note_rect` — мировой прямоугольник заметки (с учётом измеренной высоты).
/// Возвращает `Some((start, target_point))`, где `start` — ближайшая к
/// `target_point` точка на границе прямоугольника. `None`, если цель внутри
/// прямоугольника (линия не нужна) или входные координаты вырождены/неконечны.
pub fn note_leader_line(note_rect: Rect, target_point: [f32; 2]) -> Option<([f32; 2], [f32; 2])> {
    if !note_rect.x.is_finite()
        || !note_rect.y.is_finite()
        || !note_rect.width.is_finite()
        || !note_rect.height.is_finite()
        || note_rect.width <= 0.0
        || note_rect.height <= 0.0
        || !target_point[0].is_finite()
        || !target_point[1].is_finite()
        || note_rect.contains(target_point)
    {
        return None;
    }
    let start = [
        target_point[0].clamp(note_rect.x, note_rect.right()),
        target_point[1].clamp(note_rect.y, note_rect.bottom()),
    ];
    Some((start, target_point))
}

/// Точка на кубической кривой Безье (формула из `cubicGeo` макета).
pub(crate) fn cubic_point(
    start: [f32; 2],
    c1: [f32; 2],
    c2: [f32; 2],
    end: [f32; 2],
    t: f32,
) -> [f32; 2] {
    let u = 1.0 - t;
    let w0 = u * u * u;
    let w1 = 3.0 * u * u * t;
    let w2 = 3.0 * u * t * t;
    let w3 = t * t * t;
    [
        w0 * start[0] + w1 * c1[0] + w2 * c2[0] + w3 * end[0],
        w0 * start[1] + w1 * c1[1] + w2 * c2[1] + w3 * end[1],
    ]
}

/// Кубическая кривая Безье: `start → c1 → c2 → end`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubicCurve {
    pub start: [f32; 2],
    pub c1: [f32; 2],
    pub c2: [f32; 2],
    pub end: [f32; 2],
}

impl CubicCurve {
    /// Точка кривой при параметре `t` из `[0, 1]`.
    pub fn point_at(&self, t: f32) -> [f32; 2] {
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.5
        };
        cubic_point(self.start, self.c1, self.c2, self.end, t)
    }

    /// Вектор производной (ненормированная касательная) при параметре `t`.
    pub fn tangent_at(&self, t: f32) -> [f32; 2] {
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let u = 1.0 - t;
        let a = 3.0 * u * u;
        let b = 6.0 * u * t;
        let c = 3.0 * t * t;
        [
            a * (self.c1[0] - self.start[0])
                + b * (self.c2[0] - self.c1[0])
                + c * (self.end[0] - self.c2[0]),
            a * (self.c1[1] - self.start[1])
                + b * (self.c2[1] - self.c1[1])
                + c * (self.end[1] - self.c2[1]),
        ]
    }

    /// Единичное направление касательной в конце кривой (как `endDir` макета).
    pub fn end_tangent_dir(&self) -> [f32; 2] {
        normalize_or_zero(sub(self.end, self.c2))
    }
}

/// Строит кубическую кривую из `a` в `b` с изгибом `bend` (формула `cubicGeo` макета).
///
/// Конечный изгиб не ограничивается; неконечное значение заменяется на `DEFAULT_BEND`.
/// Для ограничения ползунка используйте [`clamp_bend`].
pub fn cubic_curve(a: [f32; 2], b: [f32; 2], bend: f32) -> CubicCurve {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let dist = (dx * dx + dy * dy).sqrt();
    let norm_dist = if dist > 0.0 { dist } else { 1.0 };
    let nx = -dy / norm_dist;
    let ny = dx / norm_dist;
    let bend = if bend.is_finite() { bend } else { DEFAULT_BEND };
    let k = bend * (dist * 0.5).min(ROAD_BEND_SCALE);
    let c1 = [
        a[0] + dx * CUBIC_HANDLE_RATIO + nx * k,
        a[1] + dy * CUBIC_HANDLE_RATIO + ny * k,
    ];
    let c2 = [
        b[0] - dx * CUBIC_HANDLE_RATIO + nx * k,
        b[1] - dy * CUBIC_HANDLE_RATIO + ny * k,
    ];
    CubicCurve {
        start: a,
        c1,
        c2,
        end: b,
    }
}

/// Базовая стрелка `Curved`: кривая от `a` до кончика `tip`, направление и цель `target`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurvedArrow {
    /// Итоговая кривая от `a` до `tip`.
    pub curve: CubicCurve,
    /// Кончик наконечника за `ARROW_GAP` до цели.
    pub tip: [f32; 2],
    /// Единичное направление касательной в кончике.
    pub dir: [f32; 2],
    /// Целевая точка привязки `b`.
    pub target: [f32; 2],
}

/// Базовая стрелка `Curved/Over` по формулам `roadGeometry` макета:
/// сначала находится направление в цели, затем кривая перестраивается до кончика за `ARROW_GAP`.
pub fn curved_arrow(a: [f32; 2], b: [f32; 2], bend: f32) -> CurvedArrow {
    let full = cubic_curve(a, b, bend);
    let end_dir = full.end_tangent_dir();
    let tip = [b[0] - end_dir[0] * ARROW_GAP, b[1] - end_dir[1] * ARROW_GAP];
    let curve = cubic_curve(a, tip, bend);
    let dir = curve.end_tangent_dir();
    CurvedArrow {
        curve,
        tip,
        dir,
        target: b,
    }
}

/// Точки наконечника в порядке макета: кончик, левое крыло, выемка, правое крыло.
pub fn arrow_points(
    tip: [f32; 2],
    dir: [f32; 2],
    len: f32,
    half_width: f32,
    notch: f32,
) -> [[f32; 2]; 4] {
    let normalized = normalize_or_zero(dir);
    let dir = if normalized == [0.0, 0.0] {
        [1.0, 0.0]
    } else {
        normalized
    };
    let base = [tip[0] - dir[0] * len, tip[1] - dir[1] * len];
    let perp = [-dir[1], dir[0]];
    let left = [
        base[0] + perp[0] * half_width,
        base[1] + perp[1] * half_width,
    ];
    let right = [
        base[0] - perp[0] * half_width,
        base[1] - perp[1] * half_width,
    ];
    let notch_point = [tip[0] - dir[0] * len * notch, tip[1] - dir[1] * len * notch];
    [tip, left, notch_point, right]
}

/// Точки наконечника-подложки (константы макета).
pub fn arrow_casing(tip: [f32; 2], dir: [f32; 2]) -> [[f32; 2]; 4] {
    arrow_points(
        tip,
        dir,
        ARROW_CASING_LENGTH,
        ARROW_CASING_HALF_WIDTH,
        ARROW_CASING_NOTCH,
    )
}

/// Точки основного наконечника (константы макета).
pub fn arrow_core(tip: [f32; 2], dir: [f32; 2]) -> [[f32; 2]; 4] {
    arrow_points(
        tip,
        dir,
        ARROW_CORE_LENGTH,
        ARROW_CORE_HALF_WIDTH,
        ARROW_CORE_NOTCH,
    )
}
