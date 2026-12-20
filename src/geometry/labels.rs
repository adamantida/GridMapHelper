//! Подбор позиции подписи пути без пересечений с карточками, заметками и другими подписями.
//!
//! Алгоритм повторяет `chooseRoadLabelPos` макета: кандидаты перебираются по
//! смещениям вдоль кривой и перпендикуляру к касательной; выбирается первый
//! свободный (при необходимости — из расширенного fallback-поиска), иначе — с
//! минимальной площадью пересечения.

use std::collections::HashMap;

use crate::model::{Path, PathId, Project};

use super::base::{Rect, location_card_rect, note_rect};
use super::path::{PathGeometry, all_path_geometries, path_geometry};

/// Высота плашки подписи пути (мировые px, как в макете).
pub const LABEL_HEIGHT: f32 = 28.0;

/// Зазор вокруг подписи при проверке пересечений (как в макете).
pub const LABEL_MARGIN: f32 = 6.0;

/// Шаг перебора позиций вдоль пути по доле длины дуги.
pub const LABEL_T_STEP: f32 = 0.025;

/// Число шагов в каждую сторону от середины (до 0.425).
pub const LABEL_T_STEPS: usize = 17;

/// Смещения кандидатов по нормали к пути (мировые px, порядок макета).
pub const LABEL_OFFSETS: [f32; 9] = [0.0, 24.0, -24.0, 44.0, -44.0, 64.0, -64.0, 84.0, -84.0];

/// Положительные смещения по нормали для расширенного поиска (мировые px).
///
/// Перебираются в обоих направлениях (`+d`, `-d`) только после того, как все
/// кандидаты из [`LABEL_OFFSETS`] оказались заняты.
const FALLBACK_OFFSETS: [f32; 7] = [120.0, 140.0, 160.0, 180.0, 200.0, 220.0, 240.0];

/// Число шагов в каждую сторону от середины для расширенного поиска (`t` из
/// `[0.025, 0.975]` с шагом [`LABEL_T_STEP`]).
const FALLBACK_T_STEPS: usize = 19;

/// Оценка средней ширины символа для оценки размера подписи (как в макете).
pub const LABEL_CHAR_WIDTH: f32 = 6.4;

/// Горизонтальные отступы внутри плашки подписи (как в макете).
pub const LABEL_PADDING: f32 = 14.0;

/// Минимальная ширина поля названия.
pub const LABEL_NAME_MIN_WIDTH: f32 = 48.0;

/// Максимальная ширина поля названия.
pub const LABEL_NAME_MAX_WIDTH: f32 = 250.0;

/// Минимальная ширина поля времени.
pub const LABEL_DURATION_MIN_WIDTH: f32 = 38.0;

/// Максимальная ширина поля времени.
pub const LABEL_DURATION_MAX_WIDTH: f32 = 150.0;

/// Ширина разделителя, точки-маркера и промежутков плашки (как в макете).
pub const LABEL_EXTRA_WIDTH: f32 = 46.0;

/// Плейсхолдер названия пути (используется в оценке ширины).
pub const LABEL_NAME_PLACEHOLDER: &str = "Название пути…";

/// Плейсхолдер времени в пути (используется в оценке ширины).
pub const LABEL_DURATION_PLACEHOLDER: &str = "время";

/// Результат подбора позиции подписи.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LabelPlacement {
    /// Центр плашки в мировых координатах (как `left/top` с `translate(-50%, -50%)` макета).
    pub center: [f32; 2],
    /// Прямоугольник плашки в мировых координатах.
    pub rect: Rect,
    /// Суммарная площадь пересечения с препятствиями (0 — свободная позиция).
    pub overlap_area: f32,
    /// Доля длины дуги, к которой привязан кандидат.
    pub t: f32,
    /// Смещение по нормали к касательной (мировые px).
    pub offset: f32,
}

impl LabelPlacement {
    /// Свободна ли позиция (не пересекает препятствия с учётом зазора).
    pub fn is_free(&self) -> bool {
        self.overlap_area <= 0.0
    }
}

/// Размещённая подпись конкретного пути.
#[derive(Debug, Clone, PartialEq)]
pub struct PathLabel {
    /// Идентификатор пути.
    pub path_id: PathId,
    /// Центр плашки в мировых координатах.
    pub center: [f32; 2],
    /// Прямоугольник плашки в мировых координатах.
    pub rect: Rect,
    /// Размер плашки `[ширина, высота]`.
    pub size: [f32; 2],
    /// Суммарная площадь пересечения (0 — свободная позиция).
    pub overlap_area: f32,
}

impl PathLabel {
    /// Свободна ли позиция подписи.
    pub fn is_free(&self) -> bool {
        self.overlap_area <= 0.0
    }
}

fn measure_label_part(text: &str, placeholder: &str, min_width: f32, max_width: f32) -> f32 {
    let value = if text.is_empty() { placeholder } else { text };
    let estimated = value.chars().count() as f32 * LABEL_CHAR_WIDTH;
    (estimated.ceil() + LABEL_PADDING).clamp(min_width, max_width)
}

/// Оценка ширины подписи пути (название + время) без измерения шрифта.
///
/// Повторяет эвристику `estimateLabelWidth` макета; canvas может передать точный
/// измеренный размер в [`choose_label_pos`] или [`layout_path_labels_with`].
pub fn estimate_label_width(name: &str, duration: &str) -> f32 {
    measure_label_part(
        name,
        LABEL_NAME_PLACEHOLDER,
        LABEL_NAME_MIN_WIDTH,
        LABEL_NAME_MAX_WIDTH,
    ) + measure_label_part(
        duration,
        LABEL_DURATION_PLACEHOLDER,
        LABEL_DURATION_MIN_WIDTH,
        LABEL_DURATION_MAX_WIDTH,
    ) + LABEL_EXTRA_WIDTH
}

/// Оценка размера плашки подписи `[ширина, LABEL_HEIGHT]`.
pub fn estimate_label_size(name: &str, duration: &str) -> [f32; 2] {
    [estimate_label_width(name, duration), LABEL_HEIGHT]
}

/// Строит кандидата подписи для доли длины дуги `t` и смещения `offset` по
/// нормали к касательной, суммируя пересечения с препятствиями и `placed`.
fn label_candidate(
    geometry: &PathGeometry,
    label_size: [f32; 2],
    t: f32,
    offset: f32,
    obstacles: &[Rect],
    placed: &[Rect],
) -> LabelPlacement {
    let point = geometry.point_at(t);
    let tangent = geometry.tangent_at(t);
    let normal = [-tangent[1], tangent[0]];
    let center = [point[0] + normal[0] * offset, point[1] + normal[1] * offset];
    let rect = Rect::from_center(center, label_size);
    let mut area = 0.0f32;
    for obstacle in obstacles.iter().chain(placed.iter()) {
        area += rect.overlap_area(obstacle, LABEL_MARGIN);
    }
    LabelPlacement {
        center,
        rect,
        overlap_area: area,
        t,
        offset,
    }
}

/// Подбирает позицию подписи размера `label_size` вдоль `geometry`.
///
/// `obstacles` — прямоугольники карточек и заметок (например, [`label_obstacles`]),
/// `placed` — уже размещённые подписи. Кандидаты перебираются как в
/// `chooseRoadLabelPos`: сначала `t = 0.5`, затем симметрично `0.5 ± k*LABEL_T_STEP`
/// для смещений из [`LABEL_OFFSETS`]. Возвращается первый свободный кандидат.
///
/// Если среди кандидатов макета свободной позиции нет, выполняется расширенный
/// поиск: смещения ±120…±240 px с шагом 20 px и `t` из `[0.025, 0.975]` с тем же
/// [`LABEL_MARGIN`]; возвращается первый свободный кандидат. Если свободных мест
/// нет и там, возвращается кандидат с минимальной площадью пересечения среди
/// исходных кандидатов (при равенстве — первый найденный).
pub fn choose_label_pos(
    geometry: &PathGeometry,
    label_size: [f32; 2],
    obstacles: &[Rect],
    placed: &[Rect],
) -> LabelPlacement {
    let width = if label_size[0].is_finite() && label_size[0] > 0.0 {
        label_size[0]
    } else {
        1.0
    };
    let height = if label_size[1].is_finite() && label_size[1] > 0.0 {
        label_size[1]
    } else {
        LABEL_HEIGHT
    };
    let mid = geometry.midpoint();
    let mut best = LabelPlacement {
        center: mid,
        rect: Rect::from_center(mid, [width, height]),
        overlap_area: f32::INFINITY,
        t: 0.5,
        offset: 0.0,
    };

    let mut ts = Vec::with_capacity(1 + LABEL_T_STEPS * 2);
    ts.push(0.5);
    for step in 1..=LABEL_T_STEPS {
        let delta = step as f32 * LABEL_T_STEP;
        ts.push((0.5 + delta).min(1.0));
        ts.push((0.5 - delta).max(0.0));
    }

    for &offset in &LABEL_OFFSETS {
        for &t in &ts {
            let candidate =
                label_candidate(geometry, [width, height], t, offset, obstacles, placed);
            if candidate.is_free() {
                return candidate;
            }
            if candidate.overlap_area < best.overlap_area {
                best = candidate;
            }
        }
    }

    // Расширенный поиск — только если все кандидаты макета заняты. `best` не
    // обновляется: без свободной позиции возвращается прежний минимальный overlap.
    for step in (LABEL_T_STEPS + 1)..=FALLBACK_T_STEPS {
        let delta = step as f32 * LABEL_T_STEP;
        ts.push((0.5 + delta).min(1.0));
        ts.push((0.5 - delta).max(0.0));
    }
    for &distance in &FALLBACK_OFFSETS {
        for offset in [distance, -distance] {
            for &t in &ts {
                let candidate =
                    label_candidate(geometry, [width, height], t, offset, obstacles, placed);
                if candidate.is_free() {
                    return candidate;
                }
            }
        }
    }
    best
}

/// Прямоугольники препятствий для подписей: карточки всех локаций (с рамкой и
/// табличкой) и заметки. Пути не являются препятствиями для подписей.
pub fn label_obstacles(project: &Project) -> Vec<Rect> {
    let mut obstacles = Vec::with_capacity(project.locations.len() + project.notes.len());
    for location in &project.locations {
        obstacles.push(location_card_rect(location));
    }
    for note in &project.notes {
        obstacles.push(note_rect(note));
    }
    obstacles
}

/// Подбирает позицию подписи одного пути с учётом всех карточек/заметок проекта и
/// ранее размещённых подписей `placed`. `None`, если якоря пути не найдены.
pub fn choose_path_label_pos(
    project: &Project,
    path: &Path,
    label_size: [f32; 2],
    placed: &[Rect],
) -> Option<LabelPlacement> {
    let geometry = path_geometry(project, path)?;
    let obstacles = label_obstacles(project);
    Some(choose_label_pos(&geometry, label_size, &obstacles, placed))
}

/// Размещает подписи всех путей проекта последовательно (в порядке массива путей)
/// с размерами по умолчанию из [`estimate_label_size`].
pub fn layout_path_labels(project: &Project) -> Vec<PathLabel> {
    let geometries = all_path_geometries(project);
    layout_path_labels_from_geometries(
        project,
        |path| estimate_label_size(&path.name, &path.duration),
        &geometries,
    )
}

/// Размещает подписи всех путей проекта, получая размер плашки из `label_size`.
///
/// Подписи размещаются в порядке массива `project.paths`; каждая следующая избегает
/// карточек, заметок и уже размещённых подписей. Пути с не найденными якорями
/// пропускаются.
pub fn layout_path_labels_with<F>(project: &Project, label_size: F) -> Vec<PathLabel>
where
    F: Fn(&Path) -> [f32; 2],
{
    let geometries = all_path_geometries(project);
    layout_path_labels_from_geometries(project, label_size, &geometries)
}

/// Размещает подписи, переиспользуя уже вычисленные геометрии путей.
pub(crate) fn layout_path_labels_from_geometries<F>(
    project: &Project,
    label_size: F,
    geometries: &HashMap<PathId, PathGeometry>,
) -> Vec<PathLabel>
where
    F: Fn(&Path) -> [f32; 2],
{
    let obstacles = label_obstacles(project);
    let mut placed: Vec<Rect> = Vec::with_capacity(project.paths.len());
    let mut labels = Vec::with_capacity(project.paths.len());
    for path in &project.paths {
        let Some(geometry) = geometries.get(&path.id) else {
            continue;
        };
        let size = label_size(path);
        let placement = choose_label_pos(geometry, size, &obstacles, &placed);
        placed.push(placement.rect);
        labels.push(PathLabel {
            path_id: path.id.clone(),
            center: placement.center,
            rect: placement.rect,
            size,
            overlap_area: placement.overlap_area,
        });
    }
    labels
}
