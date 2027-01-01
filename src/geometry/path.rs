//! Формы линий (`Curved`, `Flex`, `Angular`), относительные waypoints, обход
//! препятствий (`Around`), длина/середина/сэмплирование и наконечник пути.

use std::collections::HashMap;

use crate::model::{
    AnchorId, MAX_WAYPOINTS, NoteId, Path, PathId, PathRouting, PathShape, PathWaypoint, Project,
    effective_location_hidden, effective_note_hidden,
};

use super::base::{
    ARROW_GAP, CubicCurve, EPSILON, Rect, add, anchor_world_pos_by_id, arrow_casing, arrow_core,
    cross, cubic_point, curved_arrow, distance, dot, length, lerp, location_frame_rect,
    normalize_or_zero, note_rect_measured, scale, sub,
};

/// Зазор обхода чужих локаций сверх рамки изображения (мировые px).
pub const ROUTE_CLEARANCE: f32 = 18.0;

/// Радиус скругления углов маршрута `Around` для формы `Curved`.
pub const CURVE_CORNER_RADIUS: f32 = 32.0;

/// Радиус сглаживания углов маршрута `Around` для формы `Flex`.
pub const FLEX_CORNER_RADIUS: f32 = 22.0;

/// Допуск попадания в путь при hit-test (мировые px).
pub const PATH_HIT_TOLERANCE: f32 = 10.0;

/// Боковое смещение waypoints `Flex` по умолчанию (доля длины хорды).
pub const DEFAULT_FLEX_ACROSS: f32 = 0.12;

/// Продольные координаты waypoints `Flex` по умолчанию.
pub const DEFAULT_FLEX_ALONG: [f32; 2] = [1.0 / 3.0, 2.0 / 3.0];

/// Две точки `Flex` по умолчанию: `(1/3, +0.12)` и `(2/3, -0.12)`.
pub const DEFAULT_FLEX_WAYPOINTS: [PathWaypoint; 2] = [
    PathWaypoint {
        along: DEFAULT_FLEX_ALONG[0],
        across: DEFAULT_FLEX_ACROSS,
    },
    PathWaypoint {
        along: DEFAULT_FLEX_ALONG[1],
        across: -DEFAULT_FLEX_ACROSS,
    },
];

/// Сегмент итоговой геометрии пути: прямой отрезок или кубическая кривая Безье.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathSegment {
    /// Прямой отрезок до точки `to`.
    Line { to: [f32; 2] },
    /// Кубический сегмент Безье с контрольными точками `c1`, `c2` и концом `to`.
    Cubic {
        c1: [f32; 2],
        c2: [f32; 2],
        to: [f32; 2],
    },
}

impl PathSegment {
    /// Конечная точка сегмента.
    pub fn end(&self) -> [f32; 2] {
        match *self {
            PathSegment::Line { to } | PathSegment::Cubic { to, .. } => to,
        }
    }
}

/// Итоговая геометрия пути в мировых координатах: от `start` (якорь A) до `tip`
/// (кончик наконечника за `ARROW_GAP` до `target` — целевого якоря B).
#[derive(Debug, Clone, PartialEq)]
pub struct PathGeometry {
    /// Начальная точка (якорь A).
    pub start: [f32; 2],
    /// Сегменты от `start` до `tip`; пусто для вырожденного пути.
    pub segments: Vec<PathSegment>,
    /// Кончик наконечника.
    pub tip: [f32; 2],
    /// Единичное направление касательной в кончике (для наконечника).
    pub dir: [f32; 2],
    /// Целевой якорь B.
    pub target: [f32; 2],
    /// Форма линии.
    pub shape: PathShape,
    /// Фактический режим: `Over` также при fallback `Around` без препятствий/пути.
    pub routing: PathRouting,
}

impl PathGeometry {
    /// Конечная точка геометрии (кончик наконечника).
    pub fn end(&self) -> [f32; 2] {
        self.segments.last().map_or(self.start, PathSegment::end)
    }

    /// Спрямляет геометрию в ломаную с допуском `tolerance` (мировые px).
    pub fn flatten(&self, tolerance: f32) -> Vec<[f32; 2]> {
        let tolerance = if tolerance.is_finite() && tolerance > 0.0 {
            tolerance.max(0.005)
        } else {
            0.25
        };
        let mut points = vec![self.start];
        let mut current = self.start;
        for segment in &self.segments {
            match *segment {
                PathSegment::Line { to } => {
                    points.push(to);
                    current = to;
                }
                PathSegment::Cubic { c1, c2, to } => {
                    flatten_cubic(current, c1, c2, to, tolerance, 0, &mut points);
                    current = to;
                }
            }
        }
        points
    }

    /// Длина дуги итоговой геометрии (мировые px).
    pub fn length(&self) -> f32 {
        let (_, cumulative) = self.arc_table();
        cumulative.last().copied().unwrap_or(0.0)
    }

    /// Точка на геометрии по доле длины дуги `t` из `[0, 1]`.
    pub fn point_at(&self, t: f32) -> [f32; 2] {
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let (points, cumulative) = self.arc_table();
        let total = cumulative.last().copied().unwrap_or(0.0);
        if total <= 0.0 || points.len() < 2 {
            return self.start;
        }
        let target = total * t;
        let index = match cumulative.binary_search_by(|value| value.total_cmp(&target)) {
            Ok(index) => index,
            Err(index) => index.saturating_sub(1),
        };
        if index + 1 >= points.len() {
            return *points.last().unwrap_or(&self.start);
        }
        let seg_start = cumulative[index];
        let seg_end = cumulative[index + 1];
        let ratio = if seg_end > seg_start {
            ((target - seg_start) / (seg_end - seg_start)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        lerp(points[index], points[index + 1], ratio)
    }

    /// Единичная касательная в точке с долей длины дуги `t` из `[0, 1]`.
    pub fn tangent_at(&self, t: f32) -> [f32; 2] {
        const DELTA: f32 = 0.002;
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let t0 = (t - DELTA).max(0.0);
        let t1 = (t + DELTA).min(1.0);
        if t1 > t0 {
            let tangent = normalize_or_zero(sub(self.point_at(t1), self.point_at(t0)));
            if tangent != [0.0, 0.0] {
                return tangent;
            }
        }
        segments_end_dir(self.start, &self.segments)
    }

    /// Середина пути по половине длины дуги.
    pub fn midpoint(&self) -> [f32; 2] {
        self.point_at(0.5)
    }

    /// Равномерное сэмплирование по длине дуги с шагом не более `step` мировых px.
    ///
    /// Возвращает точки от начала до кончика включительно.
    pub fn sample(&self, step: f32) -> Vec<[f32; 2]> {
        if !step.is_finite() || step <= 0.0 {
            return vec![self.start];
        }
        let tolerance = (step * 0.05).clamp(0.01, 0.1);
        let (points, cumulative) = self.arc_table_with_tolerance(tolerance);
        let total = cumulative.last().copied().unwrap_or(0.0);
        if total <= 0.0 || points.len() < 2 {
            return vec![self.start];
        }
        let count = (total / step).ceil().max(1.0) as usize;
        let mut samples = Vec::with_capacity(count + 1);
        for index in 0..=count {
            let target = total * (index as f32 / count as f32);
            samples.push(point_at_length(&points, &cumulative, target));
        }
        samples
    }

    /// Минимальное расстояние от точки до спрямлённой геометрии (мировые px).
    pub fn distance_to_point(&self, point: [f32; 2]) -> f32 {
        let points = self.flatten(0.25);
        if points.len() < 2 {
            return distance(point, self.start);
        }
        let mut best = f32::INFINITY;
        for pair in points.windows(2) {
            best = best.min(point_segment_distance(point, pair[0], pair[1]));
        }
        best
    }

    /// Попадание точки в путь с допуском `tolerance` мировых px.
    pub fn hit(&self, point: [f32; 2], tolerance: f32) -> bool {
        self.distance_to_point(point) <= tolerance
    }

    /// Точки наконечника-подложки в кончике и по направлению `dir`.
    pub fn arrow_casing(&self) -> [[f32; 2]; 4] {
        arrow_casing(self.tip, self.dir)
    }

    /// Точки основного наконечника в кончике и по направлению `dir`.
    pub fn arrow_core(&self) -> [[f32; 2]; 4] {
        arrow_core(self.tip, self.dir)
    }

    /// Единичная касательная в начале пути (направление от A вдоль линии).
    pub fn start_tangent(&self) -> [f32; 2] {
        let dir = segments_start_dir(self.start, &self.segments);
        if dir == [0.0, 0.0] { self.dir } else { dir }
    }

    /// Кончик и направление обратного наконечника у начала пути.
    ///
    /// Кончик отстоит от A на `ARROW_GAP` вдоль линии (но не дальше половины
    /// длины, чтобы короткие пути не перекрывались), а направление смотрит в A.
    /// `None` для вырожденной геометрии.
    pub fn reverse_arrow(&self) -> Option<([f32; 2], [f32; 2])> {
        let start_dir = self.start_tangent();
        if start_dir == [0.0, 0.0] {
            return None;
        }
        let length = self.length();
        if !length.is_finite() || length <= EPSILON {
            return None;
        }
        let gap = ARROW_GAP.min(length * 0.5);
        Some((
            add(self.start, scale(start_dir, gap)),
            scale(start_dir, -1.0),
        ))
    }

    /// Точки подложки обратного наконечника у начала пути.
    pub fn reverse_arrow_casing(&self) -> Option<[[f32; 2]; 4]> {
        self.reverse_arrow()
            .map(|(tip, dir)| arrow_casing(tip, dir))
    }

    /// Точки ядра обратного наконечника у начала пути.
    pub fn reverse_arrow_core(&self) -> Option<[[f32; 2]; 4]> {
        self.reverse_arrow().map(|(tip, dir)| arrow_core(tip, dir))
    }

    fn arc_table(&self) -> (Vec<[f32; 2]>, Vec<f32>) {
        self.arc_table_with_tolerance(0.05)
    }

    fn arc_table_with_tolerance(&self, tolerance: f32) -> (Vec<[f32; 2]>, Vec<f32>) {
        let points = self.flatten(tolerance);
        let mut cumulative = Vec::with_capacity(points.len());
        let mut total = 0.0f32;
        if let Some(&first) = points.first() {
            cumulative.push(0.0);
            let mut previous = first;
            for &point in &points[1..] {
                total += distance(previous, point);
                cumulative.push(total);
                previous = point;
            }
        }
        (points, cumulative)
    }
}

/// Дефолтные waypoints формы `Flex`: `(along 1/3, across +0.12)` и `(along 2/3, across -0.12)`.
///
/// Единственный владелец значений по умолчанию для `Flex`; в модель они не записываются.
pub fn default_flex_waypoints() -> Vec<PathWaypoint> {
    DEFAULT_FLEX_WAYPOINTS.to_vec()
}

/// Дефолтные waypoints формы `Angular` — ортогональное Z-колено из двух точек.
///
/// Для диагональной хорды возвращает точки `(mid.x, A.y)` и `(mid.x, B.y)` при
/// `|dx| >= |dy|` либо `(A.x, mid.y)` и `(B.x, mid.y)` при `|dy| > |dx|`, переведённые
/// в `along/across` через `PathWaypoint::from_world`. Для строго горизонтальной,
/// вертикальной или вырожденной хорды возвращает пустой список: кратчайшее ортогональное
/// колено уже является прямым отрезком.
pub fn default_angular_waypoints(a: [f32; 2], b: [f32; 2]) -> Vec<PathWaypoint> {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    if !dx.is_finite() || !dy.is_finite() || dx == 0.0 || dy == 0.0 {
        return Vec::new();
    }
    let (first, second) = if dx.abs() >= dy.abs() {
        let mid_x = a[0] + dx * 0.5;
        ([mid_x, a[1]], [mid_x, b[1]])
    } else {
        let mid_y = a[1] + dy * 0.5;
        ([a[0], mid_y], [b[0], mid_y])
    };
    vec![
        PathWaypoint::from_world(a, b, first),
        PathWaypoint::from_world(a, b, second),
    ]
}

/// Дефолтные waypoints для формы (единственный владелец правил).
///
/// `Curved` — пусто; `Flex` — [`default_flex_waypoints`]; `Angular` — [`default_angular_waypoints`].
pub fn default_waypoints(a: [f32; 2], b: [f32; 2], shape: PathShape) -> Vec<PathWaypoint> {
    match shape {
        PathShape::Curved => Vec::new(),
        PathShape::Flex => default_flex_waypoints(),
        PathShape::Angular => default_angular_waypoints(a, b),
    }
}

/// Эффективные waypoints формы: сохранённые (не более `MAX_WAYPOINTS`) или дефолтные.
///
/// Для `Curved` waypoints не используются и возвращается пустой список. В модель
/// дефолтные значения не записываются.
pub fn resolved_waypoints(
    a: [f32; 2],
    b: [f32; 2],
    shape: PathShape,
    stored: &[PathWaypoint],
) -> Vec<PathWaypoint> {
    if shape == PathShape::Curved {
        return Vec::new();
    }
    if stored.is_empty() {
        default_waypoints(a, b, shape)
    } else {
        stored.iter().take(MAX_WAYPOINTS).copied().collect()
    }
}

/// Мировые позиции эффективных waypoints (для маркеров и геометрии).
pub fn resolved_waypoint_positions(
    a: [f32; 2],
    b: [f32; 2],
    shape: PathShape,
    stored: &[PathWaypoint],
) -> Vec<[f32; 2]> {
    resolved_waypoints(a, b, shape, stored)
        .into_iter()
        .map(|waypoint| waypoint.to_world(a, b))
        .collect()
}

/// Геометрия пути по проекту: находит якоря A/B и препятствия `Around`
/// (рамки эффективно видимых чужих локаций и прямоугольники эффективно видимых
/// заметок с высотой из `note_heights` или оценкой [`super::base::note_rect`]).
/// `None`, если якорь не найден.
///
/// `note_heights = None` использует оценку высоты заметок.
pub fn path_geometry_with_note_heights(
    project: &Project,
    path: &Path,
    note_heights: Option<&HashMap<NoteId, f32>>,
) -> Option<PathGeometry> {
    let a = anchor_world_pos_by_id(project, &path.from)?;
    let b = anchor_world_pos_by_id(project, &path.to)?;
    if path.routing == PathRouting::Over {
        return Some(build_over(a, b, path.shape, path.bend, &path.waypoints));
    }
    let from_index = location_index_of_anchor(project, &path.from)?;
    let to_index = location_index_of_anchor(project, &path.to)?;
    let mut obstacles: Vec<Rect> = project
        .locations
        .iter()
        .enumerate()
        .filter(|(index, location)| {
            *index != from_index
                && *index != to_index
                && !effective_location_hidden(project, location)
        })
        .map(|(_, location)| location_frame_rect(location))
        .collect();
    obstacles.extend(
        project
            .notes
            .iter()
            .filter(|note| !effective_note_hidden(project, note))
            .map(|note| note_rect_measured(note, note_heights)),
    );
    Some(path_geometry_with_obstacles(a, b, path, &obstacles))
}

/// Геометрия пути по проекту без измеренных высот заметок (оценка [`super::base::note_rect`]).
pub fn path_geometry(project: &Project, path: &Path) -> Option<PathGeometry> {
    path_geometry_with_note_heights(project, path, None)
}

/// Геометрии всех путей проекта с измеренными высотами заметок (пути с
/// несуществующими якорями пропускаются).
pub(crate) fn all_path_geometries_with_note_heights(
    project: &Project,
    note_heights: Option<&HashMap<NoteId, f32>>,
) -> HashMap<PathId, PathGeometry> {
    project
        .paths
        .iter()
        .filter_map(|path| {
            path_geometry_with_note_heights(project, path, note_heights)
                .map(|geometry| (path.id.clone(), geometry))
        })
        .collect()
}

/// Геометрии всех путей проекта (пути с несуществующими якорями пропускаются).
pub(crate) fn all_path_geometries(project: &Project) -> HashMap<PathId, PathGeometry> {
    all_path_geometries_with_note_heights(project, None)
}

/// Геометрия пути между мировыми точками `a` и `b` с явными препятствиями.
///
/// `obstacles` — прямоугольники чужих локаций (изображение + `FRAME_PAD`, например
/// [`location_frame_rect`]) и заметок в мире; для `Around` они расширяются на
/// `ROUTE_CLEARANCE` и радиус сглаживания формы. Локации source/target вызывающий
/// код исключает сам (это делает [`path_geometry_with_note_heights`]).
pub fn path_geometry_with_obstacles(
    a: [f32; 2],
    b: [f32; 2],
    path: &Path,
    obstacles: &[Rect],
) -> PathGeometry {
    build_path_geometry(
        a,
        b,
        path.shape,
        path.routing,
        path.bend,
        &path.waypoints,
        obstacles,
    )
}

/// Строит итоговую геометрию по параметрам пути.
///
/// Для `Around` без препятствий, без найденного пути или если маршрут целиком короче
/// `ARROW_GAP` (кончик за 14 px до B недостижим отсечкой) детерминированно возвращается
/// геометрия `Over` той же формы (с её `bend`/`waypoints`).
pub fn build_path_geometry(
    a: [f32; 2],
    b: [f32; 2],
    shape: PathShape,
    routing: PathRouting,
    bend: f32,
    waypoints: &[PathWaypoint],
    obstacles: &[Rect],
) -> PathGeometry {
    match routing {
        PathRouting::Over => build_over(a, b, shape, bend, waypoints),
        PathRouting::Around => {
            if obstacles.is_empty() {
                build_over(a, b, shape, bend, waypoints)
            } else {
                build_around(a, b, shape, bend, waypoints, obstacles)
            }
        }
    }
}

fn location_index_of_anchor(project: &Project, anchor_id: &AnchorId) -> Option<usize> {
    project.locations.iter().position(|location| {
        location
            .anchors
            .iter()
            .any(|anchor| &anchor.id == anchor_id)
    })
}

fn build_over(
    a: [f32; 2],
    b: [f32; 2],
    shape: PathShape,
    bend: f32,
    waypoints: &[PathWaypoint],
) -> PathGeometry {
    match shape {
        PathShape::Curved => {
            let arrow = curved_arrow(a, b, bend);
            let CubicCurve { c1, c2, end, .. } = arrow.curve;
            PathGeometry {
                start: a,
                segments: vec![PathSegment::Cubic { c1, c2, to: end }],
                tip: arrow.tip,
                dir: arrow.dir,
                target: b,
                shape,
                routing: PathRouting::Over,
            }
        }
        PathShape::Flex => {
            let positions = resolved_waypoint_positions(a, b, shape, waypoints);
            build_flex_geometry(a, b, &positions, shape, PathRouting::Over)
        }
        PathShape::Angular => {
            let positions = resolved_waypoint_positions(a, b, shape, waypoints);
            build_angular_geometry(a, b, &positions, shape, PathRouting::Over)
        }
    }
}

fn build_flex_geometry(
    a: [f32; 2],
    b: [f32; 2],
    waypoints: &[[f32; 2]],
    shape: PathShape,
    routing: PathRouting,
) -> PathGeometry {
    let mut full = Vec::with_capacity(waypoints.len() + 2);
    full.push(a);
    full.extend_from_slice(waypoints);
    full.push(b);
    let end_dir = end_direction(&full);
    let tip = [b[0] - end_dir[0] * ARROW_GAP, b[1] - end_dir[1] * ARROW_GAP];
    let mut knots = Vec::with_capacity(full.len());
    knots.push(a);
    knots.extend_from_slice(waypoints);
    knots.push(tip);
    let segments = catmull_rom_segments(&knots);
    let dir = end_direction(&knots);
    PathGeometry {
        start: a,
        segments,
        tip,
        dir,
        target: b,
        shape,
        routing,
    }
}

fn build_angular_geometry(
    a: [f32; 2],
    b: [f32; 2],
    waypoints: &[[f32; 2]],
    shape: PathShape,
    routing: PathRouting,
) -> PathGeometry {
    let mut full = Vec::with_capacity(waypoints.len() + 2);
    full.push(a);
    full.extend_from_slice(waypoints);
    full.push(b);
    let end_dir = end_direction(&full);
    let tip = [b[0] - end_dir[0] * ARROW_GAP, b[1] - end_dir[1] * ARROW_GAP];
    let mut points = Vec::with_capacity(full.len());
    points.push(a);
    points.extend_from_slice(waypoints);
    points.push(tip);
    let mut segments = Vec::new();
    let mut current = a;
    for &point in &points[1..] {
        if distance(current, point) > EPSILON {
            segments.push(PathSegment::Line { to: point });
            current = point;
        }
    }
    let dir = end_direction(&points);
    PathGeometry {
        start: a,
        segments,
        tip,
        dir,
        target: b,
        shape,
        routing,
    }
}

fn end_direction(points: &[[f32; 2]]) -> [f32; 2] {
    let Some((&end, rest)) = points.split_last() else {
        return [0.0, 0.0];
    };
    for point in rest.iter().rev() {
        let dir = normalize_or_zero(sub(end, *point));
        if dir != [0.0, 0.0] {
            return dir;
        }
    }
    [0.0, 0.0]
}

fn catmull_rom_segments(points: &[[f32; 2]]) -> Vec<PathSegment> {
    let count = points.len();
    if count < 2 {
        return Vec::new();
    }
    let mut segments = Vec::with_capacity(count - 1);
    for index in 0..count - 1 {
        let p0 = if index == 0 {
            points[0]
        } else {
            points[index - 1]
        };
        let p1 = points[index];
        let p2 = points[index + 1];
        let p3 = if index + 2 < count {
            points[index + 2]
        } else {
            points[count - 1]
        };
        let m1 = if index == 0 {
            sub(p2, p1)
        } else {
            scale(sub(p2, p0), 0.5)
        };
        let m2 = if index + 2 >= count {
            sub(p2, p1)
        } else {
            scale(sub(p3, p1), 0.5)
        };
        let c1 = add(p1, scale(m1, 1.0 / 3.0));
        let c2 = sub(p2, scale(m2, 1.0 / 3.0));
        segments.push(PathSegment::Cubic { c1, c2, to: p2 });
    }
    segments
}

fn corner_radius(shape: PathShape) -> f32 {
    match shape {
        PathShape::Curved => CURVE_CORNER_RADIUS,
        PathShape::Flex => FLEX_CORNER_RADIUS,
        PathShape::Angular => 0.0,
    }
}

fn build_around(
    a: [f32; 2],
    b: [f32; 2],
    shape: PathShape,
    bend: f32,
    waypoints: &[PathWaypoint],
    obstacles: &[Rect],
) -> PathGeometry {
    if !a[0].is_finite() || !a[1].is_finite() || !b[0].is_finite() || !b[1].is_finite() {
        return build_over(a, b, shape, bend, waypoints);
    }
    let radius = corner_radius(shape);
    let mut has_obstacle = false;
    let mut chord_blocked = false;
    for obstacle in obstacles {
        let Some(clearance) = clearance_rect(obstacle) else {
            continue;
        };
        has_obstacle = true;
        if point_strictly_inside(a, &clearance) || point_strictly_inside(b, &clearance) {
            return build_over(a, b, shape, bend, waypoints);
        }
        if segment_hits_open_rect(a, b, &clearance) {
            chord_blocked = true;
        }
    }
    if !has_obstacle {
        return build_over(a, b, shape, bend, waypoints);
    }
    if !chord_blocked {
        return straight_around_geometry(a, b, shape)
            .unwrap_or_else(|| build_over(a, b, shape, bend, waypoints));
    }

    let pairs = obstacle_pairs(obstacles, radius);
    if pairs.is_empty() {
        return build_over(a, b, shape, bend, waypoints);
    }
    let mut active = vec![false; pairs.len()];
    for (index, (clearance, _)) in pairs.iter().enumerate() {
        if segment_hits_open_rect(a, b, clearance) {
            active[index] = true;
        }
    }

    // Ленивое расширение набора препятствий: сначала только те, что пересекают хорду;
    // остальные добавляются, только если найденный маршрут задевает их routing-rect.
    loop {
        let active_count = active.iter().filter(|&&is_active| is_active).count();
        let mut clearance_rects = Vec::with_capacity(active_count);
        let mut routing_rects = Vec::with_capacity(active_count);
        for (index, (clearance, routing)) in pairs.iter().enumerate() {
            if active[index] {
                clearance_rects.push(*clearance);
                routing_rects.push(*routing);
            }
        }
        let Some(route) = visibility_route(a, b, &clearance_rects, &routing_rects) else {
            return build_over(a, b, shape, bend, waypoints);
        };
        let route = simplify_route(&route);
        if route.len() < 2 {
            return build_over(a, b, shape, bend, waypoints);
        }

        let mut added_obstacle = false;
        for (index, (_, routing)) in pairs.iter().enumerate() {
            if active[index] {
                continue;
            }
            if route_hits_rect(&route, routing) {
                active[index] = true;
                added_obstacle = true;
            }
        }
        if added_obstacle {
            continue;
        }

        let segments = if shape == PathShape::Angular {
            polyline_segments(&route)
        } else {
            fillet_route(&route, radius)
        };
        let dir = segments_end_dir(a, &segments);
        let full = PathGeometry {
            start: a,
            segments,
            tip: b,
            dir,
            target: b,
            shape,
            routing: PathRouting::Around,
        };
        return match trim_path_end(full, ARROW_GAP) {
            Some(trimmed) => trimmed,
            None => build_over(a, b, shape, bend, waypoints),
        };
    }
}

fn valid_rect(rect: &Rect) -> bool {
    rect.width > 0.0
        && rect.height > 0.0
        && rect.x.is_finite()
        && rect.y.is_finite()
        && rect.width.is_finite()
        && rect.height.is_finite()
}

fn clearance_rect(obstacle: &Rect) -> Option<Rect> {
    let clearance = obstacle.inflate(ROUTE_CLEARANCE);
    valid_rect(&clearance).then_some(clearance)
}

/// Канонически упорядоченные пары `(clearance, routing)` для препятствий:
/// clearance = рамка + `ROUTE_CLEARANCE`, routing = clearance + радиус сглаживания.
fn obstacle_pairs(obstacles: &[Rect], radius: f32) -> Vec<(Rect, Rect)> {
    let mut pairs: Vec<(Rect, Rect)> = obstacles
        .iter()
        .filter_map(|obstacle| {
            let clearance = clearance_rect(obstacle)?;
            let routing = if radius > 0.0 {
                obstacle.inflate(ROUTE_CLEARANCE + radius)
            } else {
                clearance
            };
            valid_rect(&routing).then_some((clearance, routing))
        })
        .collect();
    pairs.sort_by(|(a, _), (b, _)| {
        a.x.total_cmp(&b.x)
            .then_with(|| a.y.total_cmp(&b.y))
            .then_with(|| a.width.total_cmp(&b.width))
            .then_with(|| a.height.total_cmp(&b.height))
    });
    pairs.dedup_by(|a, b| a.0 == b.0);
    pairs
}

/// Прямая Around-геометрия для свободной хорды: отрезок A → tip (кончик за
/// `ARROW_GAP` до B), без построения видимости-графа. `None`, если хорда короче
/// `ARROW_GAP` (тогда вызывающий переходит на Over-fallback).
fn straight_around_geometry(a: [f32; 2], b: [f32; 2], shape: PathShape) -> Option<PathGeometry> {
    let dir = normalize_or_zero(sub(b, a));
    let full = PathGeometry {
        start: a,
        segments: vec![PathSegment::Line { to: b }],
        tip: b,
        dir,
        target: b,
        shape,
        routing: PathRouting::Around,
    };
    trim_path_end(full, ARROW_GAP)
}

fn route_hits_rect(route: &[[f32; 2]], rect: &Rect) -> bool {
    route
        .windows(2)
        .any(|pair| segment_hits_open_rect(pair[0], pair[1], rect))
}

fn point_strictly_inside(point: [f32; 2], rect: &Rect) -> bool {
    let inset = 1.0e-3;
    point[0] > rect.x + inset
        && point[0] < rect.right() - inset
        && point[1] > rect.y + inset
        && point[1] < rect.bottom() - inset
}

/// Видимость-граф по углам расширенных прямоугольников (`routing_rects` — запас
/// обхода плюс радиус сглаживания) и Дейкстра от `a` до `b`.
///
/// Рёбра между углами проверяются по `routing_rects`, а рёбра от/к якорям A и B —
/// по `clearance_rects` (якорь может лежать в полосе запаса радиуса у чужой карточки).
fn visibility_route(
    a: [f32; 2],
    b: [f32; 2],
    clearance_rects: &[Rect],
    routing_rects: &[Rect],
) -> Option<Vec<[f32; 2]>> {
    if !a[0].is_finite() || !a[1].is_finite() || !b[0].is_finite() || !b[1].is_finite() {
        return None;
    }
    let mut nodes: Vec<[f32; 2]> = vec![a, b];
    for rect in routing_rects {
        let corners = [
            [rect.x, rect.y],
            [rect.right(), rect.y],
            [rect.right(), rect.bottom()],
            [rect.x, rect.bottom()],
        ];
        for corner in corners {
            if routing_rects
                .iter()
                .any(|other| point_strictly_inside(corner, other))
            {
                continue;
            }
            if !nodes.iter().any(|node| distance(*node, corner) <= EPSILON) {
                nodes.push(corner);
            }
        }
    }
    let count = nodes.len();
    let mut adjacency: Vec<Vec<(usize, f32)>> = vec![Vec::new(); count];
    for i in 0..count {
        for j in (i + 1)..count {
            let blockers = if i < 2 || j < 2 {
                clearance_rects
            } else {
                routing_rects
            };
            if segment_clear(nodes[i], nodes[j], blockers) {
                let weight = distance(nodes[i], nodes[j]);
                adjacency[i].push((j, weight));
                adjacency[j].push((i, weight));
            }
        }
    }

    let mut dist = vec![f32::INFINITY; count];
    let mut previous: Vec<Option<usize>> = vec![None; count];
    let mut visited = vec![false; count];
    dist[0] = 0.0;
    for _ in 0..count {
        let mut best: Option<usize> = None;
        for i in 0..count {
            if visited[i] || !dist[i].is_finite() {
                continue;
            }
            if best.is_none_or(|current| dist[i] < dist[current]) {
                best = Some(i);
            }
        }
        let Some(node) = best else {
            break;
        };
        if node == 1 {
            break;
        }
        visited[node] = true;
        for &(next, weight) in &adjacency[node] {
            if visited[next] {
                continue;
            }
            let candidate = dist[node] + weight;
            if candidate < dist[next] {
                dist[next] = candidate;
                previous[next] = Some(node);
            }
        }
    }
    if !dist[1].is_finite() {
        return None;
    }
    let mut route = Vec::new();
    let mut cursor = Some(1usize);
    while let Some(index) = cursor {
        route.push(nodes[index]);
        cursor = previous[index];
    }
    route.reverse();
    Some(route)
}

fn segment_clear(p: [f32; 2], q: [f32; 2], rects: &[Rect]) -> bool {
    rects.iter().all(|rect| !segment_hits_open_rect(p, q, rect))
}

/// Пересекает ли отрезок внутренность прямоугольника (касание границы разрешено).
fn segment_hits_open_rect(p: [f32; 2], q: [f32; 2], rect: &Rect) -> bool {
    let inset = 1.0e-3;
    let min_x = rect.x + inset;
    let max_x = rect.right() - inset;
    let min_y = rect.y + inset;
    let max_y = rect.bottom() - inset;
    if min_x >= max_x || min_y >= max_y {
        return false;
    }
    if p[0].max(q[0]) <= min_x
        || p[0].min(q[0]) >= max_x
        || p[1].max(q[1]) <= min_y
        || p[1].min(q[1]) >= max_y
    {
        return false;
    }
    let dx = q[0] - p[0];
    let dy = q[1] - p[1];
    let mut t0 = 0.0f32;
    let mut t1 = 1.0f32;
    for (origin, delta, low, high) in [(p[0], dx, min_x, max_x), (p[1], dy, min_y, max_y)] {
        if delta.abs() < 1.0e-9 {
            if origin <= low || origin >= high {
                return false;
            }
        } else {
            let mut ta = (low - origin) / delta;
            let mut tb = (high - origin) / delta;
            if ta > tb {
                std::mem::swap(&mut ta, &mut tb);
            }
            t0 = t0.max(ta);
            t1 = t1.min(tb);
            if t0 > t1 {
                return false;
            }
        }
    }
    true
}

fn simplify_route(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut simplified: Vec<[f32; 2]> = Vec::with_capacity(points.len());
    for &point in points {
        if let Some(&last) = simplified.last()
            && distance(last, point) <= EPSILON
        {
            continue;
        }
        while simplified.len() >= 2 {
            let a = simplified[simplified.len() - 2];
            let b = simplified[simplified.len() - 1];
            let ab = sub(b, a);
            let bp = sub(point, b);
            let product = length(ab) * length(bp);
            if product > 0.0 && cross(ab, bp).abs() <= 1.0e-5 * product && dot(ab, bp) >= 0.0 {
                simplified.pop();
            } else {
                break;
            }
        }
        simplified.push(point);
    }
    simplified
}

fn polyline_segments(route: &[[f32; 2]]) -> Vec<PathSegment> {
    let mut segments = Vec::new();
    let Some(&first) = route.first() else {
        return segments;
    };
    let mut current = first;
    for &point in &route[1..] {
        if distance(current, point) > EPSILON {
            segments.push(PathSegment::Line { to: point });
            current = point;
        }
    }
    segments
}

fn push_line(segments: &mut Vec<PathSegment>, from: [f32; 2], to: [f32; 2]) {
    if distance(from, to) > EPSILON {
        segments.push(PathSegment::Line { to });
    }
}

fn fillet_route(route: &[[f32; 2]], radius: f32) -> Vec<PathSegment> {
    let mut segments = Vec::new();
    if route.len() < 2 {
        return segments;
    }
    let Some(&last_point) = route.last() else {
        return segments;
    };
    let mut current = route[0];
    for index in 1..route.len() - 1 {
        let previous = route[index - 1];
        let vertex = route[index];
        let next = route[index + 1];
        let incoming = normalize_or_zero(sub(vertex, previous));
        let outgoing = normalize_or_zero(sub(next, vertex));
        if incoming == [0.0, 0.0] || outgoing == [0.0, 0.0] {
            continue;
        }
        let turn_cross = cross(incoming, outgoing);
        let turn_dot = dot(incoming, outgoing);
        let theta = turn_cross.abs().atan2(turn_dot);
        let tan_half = (theta * 0.5).tan();
        let straight_or_reversal = theta <= EPSILON
            || (std::f32::consts::PI - theta) <= 1.0e-3
            || !tan_half.is_finite()
            || tan_half <= 0.0;
        if straight_or_reversal {
            push_line(&mut segments, current, vertex);
            current = vertex;
            continue;
        }
        let len_prev = distance(previous, vertex);
        let len_next = distance(vertex, next);
        let effective_radius = radius
            .min(len_prev * 0.5 / tan_half)
            .min(len_next * 0.5 / tan_half);
        if !effective_radius.is_finite() || effective_radius <= 1.0e-3 {
            push_line(&mut segments, current, vertex);
            current = vertex;
            continue;
        }
        let tangent_len = effective_radius * tan_half;
        let tangent_in = sub(vertex, scale(incoming, tangent_len));
        let tangent_out = add(vertex, scale(outgoing, tangent_len));
        let handle = (4.0 / 3.0) * (theta * 0.25).tan() * effective_radius;
        let c1 = add(tangent_in, scale(incoming, handle));
        let c2 = sub(tangent_out, scale(outgoing, handle));
        push_line(&mut segments, current, tangent_in);
        segments.push(PathSegment::Cubic {
            c1,
            c2,
            to: tangent_out,
        });
        current = tangent_out;
    }
    push_line(&mut segments, current, last_point);
    segments
}

fn segments_end_dir(start: [f32; 2], segments: &[PathSegment]) -> [f32; 2] {
    let mut previous = start;
    let mut dir = [0.0, 0.0];
    for segment in segments {
        match *segment {
            PathSegment::Line { to } => {
                let line_dir = normalize_or_zero(sub(to, previous));
                if line_dir != [0.0, 0.0] {
                    dir = line_dir;
                }
                previous = to;
            }
            PathSegment::Cubic { c2, to, .. } => {
                let mut cubic_dir = normalize_or_zero(sub(to, c2));
                if cubic_dir == [0.0, 0.0] {
                    cubic_dir = normalize_or_zero(sub(to, previous));
                }
                if cubic_dir != [0.0, 0.0] {
                    dir = cubic_dir;
                }
                previous = to;
            }
        }
    }
    dir
}

fn segments_start_dir(start: [f32; 2], segments: &[PathSegment]) -> [f32; 2] {
    let mut current = start;
    for segment in segments {
        match *segment {
            PathSegment::Line { to } => {
                let line_dir = normalize_or_zero(sub(to, current));
                if line_dir != [0.0, 0.0] {
                    return line_dir;
                }
                current = to;
            }
            PathSegment::Cubic { c1, c2, to } => {
                let mut cubic_dir = normalize_or_zero(sub(c1, current));
                if cubic_dir == [0.0, 0.0] {
                    cubic_dir = normalize_or_zero(sub(c2, current));
                }
                if cubic_dir == [0.0, 0.0] {
                    cubic_dir = normalize_or_zero(sub(to, current));
                }
                if cubic_dir != [0.0, 0.0] {
                    return cubic_dir;
                }
                current = to;
            }
        }
    }
    [0.0, 0.0]
}

fn segment_length(start: [f32; 2], segment: &PathSegment) -> f32 {
    match *segment {
        PathSegment::Line { to } => distance(start, to),
        PathSegment::Cubic { c1, c2, to } => cubic_arc_length(start, c1, c2, to, 1.0),
    }
}

fn cubic_arc_length(start: [f32; 2], c1: [f32; 2], c2: [f32; 2], end: [f32; 2], t_end: f32) -> f32 {
    const STEPS: usize = 32;
    let mut total = 0.0f32;
    let mut previous = cubic_point(start, c1, c2, end, 0.0);
    for step in 1..=STEPS {
        let t = t_end * (step as f32 / STEPS as f32);
        let point = cubic_point(start, c1, c2, end, t);
        total += distance(previous, point);
        previous = point;
    }
    total
}

/// Бинарный поиск параметра сегмента, при котором расстояние до цели равно `gap`.
///
/// Инвариант: на `low` расстояние больше `gap`, на `high` — не больше `gap`.
fn bisect_distance_parameter(
    mut low: f32,
    mut high: f32,
    gap: f32,
    mut distance_at: impl FnMut(f32) -> f32,
) -> f32 {
    for _ in 0..60 {
        let mid = (low + high) * 0.5;
        if distance_at(mid) > gap {
            low = mid;
        } else {
            high = mid;
        }
    }
    (low + high) * 0.5
}

/// Укорачивает конец геометрии до точки, евклидово расстояние от которой до цели
/// равно `gap` (кончик наконечника ровно за `ARROW_GAP` до целевого якоря).
///
/// Поиск идёт от конца пути назад: для прямого последнего участка кончик совпадает
/// с `B - dir*gap`; если последний прямой участок короче `gap`, точка отсечения
/// находится на предыдущем (скруглённом) сегменте, а касательная берётся в этой точке.
///
/// `None`, если маршрут целиком короче `gap` (точки отсечения нет) — тогда
/// вызывающий код детерминированно переходит на `Over`-геометрию той же формы.
fn trim_path_end(geometry: PathGeometry, gap: f32) -> Option<PathGeometry> {
    if geometry.segments.is_empty() || !gap.is_finite() || gap <= 0.0 {
        return None;
    }
    let target = geometry.target;
    let count = geometry.segments.len();
    let mut starts: Vec<[f32; 2]> = Vec::with_capacity(count);
    let mut lengths: Vec<f32> = Vec::with_capacity(count);
    let mut current = geometry.start;
    for segment in &geometry.segments {
        starts.push(current);
        lengths.push(segment_length(current, segment));
        current = segment.end();
    }

    let mut end_point = current;
    let mut cut: Option<(usize, f32)> = None;
    for index in (0..count).rev() {
        let start = starts[index];
        if lengths[index] <= EPSILON {
            end_point = start;
            continue;
        }
        let start_distance = distance(start, target);
        let end_distance = distance(end_point, target);
        if start_distance >= gap && end_distance <= gap {
            let t = match geometry.segments[index] {
                PathSegment::Line { to } => bisect_distance_parameter(0.0, 1.0, gap, |t| {
                    distance(lerp(start, to, t), target)
                }),
                PathSegment::Cubic { c1, c2, to } => {
                    bisect_distance_parameter(0.0, 1.0, gap, |t| {
                        distance(cubic_point(start, c1, c2, to, t), target)
                    })
                }
            };
            cut = Some((index, t));
            break;
        }
        end_point = start;
    }
    let (index, t) = cut?;

    let start = starts[index];
    let t = t.clamp(0.0, 1.0);
    let mut trimmed: Vec<PathSegment> = geometry.segments[..index].to_vec();
    match geometry.segments[index] {
        PathSegment::Line { to } => {
            trimmed.push(PathSegment::Line {
                to: lerp(start, to, t),
            });
        }
        PathSegment::Cubic { c1, c2, to } => {
            let p01 = lerp(start, c1, t);
            let p12 = lerp(c1, c2, t);
            let p23 = lerp(c2, to, t);
            let p012 = lerp(p01, p12, t);
            let p123 = lerp(p12, p23, t);
            let p0123 = lerp(p012, p123, t);
            trimmed.push(PathSegment::Cubic {
                c1: p01,
                c2: p012,
                to: p0123,
            });
        }
    }
    let tip = trimmed.last().map_or(start, PathSegment::end);
    let dir = segments_end_dir(geometry.start, &trimmed);
    Some(PathGeometry {
        start: geometry.start,
        segments: trimmed,
        tip,
        dir,
        target: geometry.target,
        shape: geometry.shape,
        routing: geometry.routing,
    })
}

fn point_at_length(points: &[[f32; 2]], cumulative: &[f32], target: f32) -> [f32; 2] {
    if points.len() < 2 || cumulative.len() < 2 {
        return points.first().copied().unwrap_or([0.0, 0.0]);
    }
    let total = cumulative[cumulative.len() - 1];
    if target <= 0.0 || total <= 0.0 {
        return points[0];
    }
    if target >= total {
        return points[points.len() - 1];
    }
    let index = match cumulative.binary_search_by(|value| value.total_cmp(&target)) {
        Ok(index) => index,
        Err(index) => index.saturating_sub(1),
    };
    if index + 1 >= points.len() {
        return points[points.len() - 1];
    }
    let seg_start = cumulative[index];
    let seg_end = cumulative[index + 1];
    let ratio = if seg_end > seg_start {
        ((target - seg_start) / (seg_end - seg_start)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    lerp(points[index], points[index + 1], ratio)
}

fn flatten_cubic(
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    p3: [f32; 2],
    tolerance: f32,
    depth: u32,
    out: &mut Vec<[f32; 2]>,
) {
    let d1 = point_line_distance(p1, p0, p3);
    let d2 = point_line_distance(p2, p0, p3);
    if depth >= 12 || d1.max(d2) <= tolerance {
        out.push(p3);
        return;
    }
    let p01 = lerp(p0, p1, 0.5);
    let p12 = lerp(p1, p2, 0.5);
    let p23 = lerp(p2, p3, 0.5);
    let p012 = lerp(p01, p12, 0.5);
    let p123 = lerp(p12, p23, 0.5);
    let p0123 = lerp(p012, p123, 0.5);
    flatten_cubic(p0, p01, p012, p0123, tolerance, depth + 1, out);
    flatten_cubic(p0123, p123, p23, p3, tolerance, depth + 1, out);
}

fn point_line_distance(point: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let ab = sub(b, a);
    let len = length(ab);
    if len <= 1.0e-9 {
        return distance(point, a);
    }
    cross(ab, sub(point, a)).abs() / len
}

fn point_segment_distance(point: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let ab = sub(b, a);
    let len_sq = dot(ab, ab);
    if len_sq <= 1.0e-12 {
        return distance(point, a);
    }
    let t = (dot(sub(point, a), ab) / len_sq).clamp(0.0, 1.0);
    distance(point, add(a, scale(ab, t)))
}
