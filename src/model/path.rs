//! Пути, их формы, прохождение и относительные точки-изгибы.

use serde::{Deserialize, Serialize};

use super::ids::{AnchorId, PathId};
use super::limits::{DEFAULT_PATH_Z, DEFAULT_TRAVEL_HOURS};

/// Вид пути.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PathKind {
    #[default]
    Road,
    Trail,
    Secret,
}

/// Форма линии пути.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PathShape {
    #[default]
    Curved,
    Flex,
    Angular,
}

/// Режим прохождения пути относительно чужих локаций.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PathRouting {
    #[default]
    Over,
    Around,
}

/// Направленный путь между двумя точками привязки.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Path {
    pub id: PathId,
    pub from: AnchorId,
    pub to: AnchorId,
    pub name: String,
    pub duration: String,
    #[serde(default = "default_travel_hours")]
    pub travel_hours: f32,
    #[serde(default)]
    pub kind: PathKind,
    #[serde(default)]
    pub shape: PathShape,
    #[serde(default)]
    pub routing: PathRouting,
    #[serde(default)]
    pub bend: f32,
    #[serde(default)]
    pub waypoints: Vec<PathWaypoint>,
    pub description: String,
    #[serde(default = "default_path_z")]
    pub z_index: i32,
}

/// Точка-изгиб пути в координатах относительно хорды A→B.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathWaypoint {
    pub along: f32,
    pub across: f32,
}

impl PathWaypoint {
    /// Переводит относительные координаты в мировую точку:
    /// `A + along * (B - A) + across * perp(B - A)`, где `perp(dx, dy) = (-dy, dx)`.
    pub fn to_world(self, a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let perp = [-dy, dx];
        [
            a[0] + self.along * dx + self.across * perp[0],
            a[1] + self.along * dy + self.across * perp[1],
        ]
    }

    /// Обратное преобразование мировой точки в относительные координаты.
    /// При `a == b` возвращает `(0.0, 0.0)` без `NaN`.
    pub fn from_world(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> Self {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len_sq = dx * dx + dy * dy;
        if len_sq == 0.0 {
            return Self {
                along: 0.0,
                across: 0.0,
            };
        }
        let perp = [-dy, dx];
        let px = p[0] - a[0];
        let py = p[1] - a[1];
        Self {
            along: (px * dx + py * dy) / len_sq,
            across: (px * perp[0] + py * perp[1]) / len_sq,
        }
    }
}

/// Разбирает подпись времени в пути (`«3 дня»`, `«4 часа»`, `«1 ночь»`) в часы.
///
/// Число должно быть положительным целым или десятичным (разделитель `.` или `,`);
/// регистр единицы не важен, пробелы по краям и между числом и единицей допускаются.
/// Возвращает `None` для пустой строки, мусора, отсутствия единицы,
/// неположительного/неконечного числа или неконечного результата.
/// Значение по умолчанию не подставляет.
pub fn parse_duration_hours(duration: &str) -> Option<f32> {
    let trimmed = duration.trim();
    if trimmed.is_empty() {
        return None;
    }

    let number_end = trimmed
        .char_indices()
        .find(|&(_, ch)| !(ch.is_ascii_digit() || matches!(ch, '.' | ',')))
        .map_or(trimmed.len(), |(index, _)| index);
    let amount = parse_positive_decimal(&trimmed[..number_end])?;

    let unit = trimmed[number_end..].trim_start().to_lowercase();
    let hours_per_unit = match unit.as_str() {
        "день" | "дня" | "дней" => 24.0,
        "ночь" | "ночи" | "ночей" => 8.0,
        "час" | "часа" | "часов" => 1.0,
        _ => return None,
    };

    let hours = amount * hours_per_unit;
    (hours.is_finite() && hours > 0.0).then_some(hours)
}

fn parse_positive_decimal(token: &str) -> Option<f32> {
    let (integer, fraction) = match token.split_once(['.', ',']) {
        Some((integer, fraction)) => (integer, Some(fraction)),
        None => (token, None),
    };
    let fraction_valid = fraction.is_none_or(|fraction| {
        !fraction.is_empty() && fraction.bytes().all(|byte| byte.is_ascii_digit())
    });
    if integer.is_empty() || !integer.bytes().all(|byte| byte.is_ascii_digit()) || !fraction_valid {
        return None;
    }

    let amount: f32 = token.replace(',', ".").parse().ok()?;
    (amount.is_finite() && amount > 0.0).then_some(amount)
}

fn default_travel_hours() -> f32 {
    DEFAULT_TRAVEL_HOURS
}

fn default_path_z() -> i32 {
    DEFAULT_PATH_Z
}
