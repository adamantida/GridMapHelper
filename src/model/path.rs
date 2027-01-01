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
    /// Двунаправленная стрелка: наконечники на обоих концах, путь доступен
    /// в калькуляторе маршрутов и матрице в обе стороны.
    #[serde(default)]
    pub bidirectional: bool,
    #[serde(default)]
    pub bend: f32,
    #[serde(default)]
    pub waypoints: Vec<PathWaypoint>,
    pub description: String,
    #[serde(default = "default_path_z")]
    pub z_index: i32,
    /// Путь скрыт (наследуется от скрытых локаций концов).
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub hidden: bool,
    /// Путь заблокирован для изменений.
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub locked: bool,
}

/// Точка-изгиб пути в координатах относительно хорды A→B.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathWaypoint {
    pub along: f32,
    pub across: f32,
}

/// Единица времени в пути, выбираемая в инспекторе.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TimeUnit {
    /// Секунды.
    Second,
    /// Минуты.
    Minute,
    /// Часы.
    Hour,
    /// Дни (24 часа).
    Day,
}

impl TimeUnit {
    /// Все единицы в порядке выбора.
    pub const ALL: [Self; 4] = [Self::Second, Self::Minute, Self::Hour, Self::Day];

    /// Короткая подпись для выпадающего списка.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Second => "сек",
            Self::Minute => "мин",
            Self::Hour => "час",
            Self::Day => "день",
        }
    }

    /// Сколько часов в одной единице.
    #[must_use]
    pub const fn hours_per_unit(self) -> f32 {
        match self {
            Self::Second => 1.0 / 3600.0,
            Self::Minute => 1.0 / 60.0,
            Self::Hour => 1.0,
            Self::Day => 24.0,
        }
    }

    /// Русские формы существительного: `(1, 2, 5)`.
    #[must_use]
    pub const fn plural_forms(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Second => ("секунда", "секунды", "секунд"),
            Self::Minute => ("минута", "минуты", "минут"),
            Self::Hour => ("час", "часа", "часов"),
            Self::Day => ("день", "дня", "дней"),
        }
    }

    /// Подпись времени в пути для числа `value` в этой единице.
    ///
    /// Целые числа согласуются с числом (1 час, 2 часа, 5 часов); дробные
    /// используют форму для 2–4 (1,5 часа, 0,5 дня).
    #[must_use]
    pub fn format_duration(self, value: f32) -> String {
        let quantity = format_quantity(value);
        let (one, few, many) = self.plural_forms();
        let form = if value.is_finite() && (value - value.round()).abs() > 1.0e-6 {
            few
        } else {
            let rounded = value.abs().round() as i64;
            let mod100 = rounded % 100;
            let mod10 = rounded % 10;
            if (11..=14).contains(&mod100) {
                many
            } else if mod10 == 1 {
                one
            } else if (2..=4).contains(&mod10) {
                few
            } else {
                many
            }
        };
        format!("{quantity} {form}")
    }
}

fn format_quantity(value: f32) -> String {
    let rounded = (value * 1000.0).round() / 1000.0;
    if (rounded - rounded.round()).abs() < 1.0e-6 {
        format!("{}", rounded.round() as i64)
    } else {
        let text = format!("{rounded:.3}");
        text.trim_end_matches('0')
            .trim_end_matches('.')
            .replace('.', ",")
    }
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

/// Разбирает подпись времени в пути (`«3 дня»`, `«4 часа»`, `«1 ночь»`,
/// `«30 мин»`, `«45 сек»`) в часы.
///
/// Число должно быть положительным целым или десятичным (разделитель `.` или `,`);
/// регистр единицы не важен, пробелы по краям и между числом и единицей допускаются.
/// Возвращает `None` для пустой строки, мусора, отсутствия единицы,
/// неположительного/неконечного числа или неконечного результата.
/// Значение по умолчанию не подставляет.
pub fn parse_duration_hours(duration: &str) -> Option<f32> {
    let (amount, unit) = parse_duration_to_unit(duration)?;
    let hours = amount * unit.hours_per_unit();
    (hours.is_finite() && hours > 0.0).then_some(hours)
}

/// Разбирает подпись времени в пути в пару `(значение, единица)`.
///
/// Поддерживаются секунды (`сек`, `секунда`, `секунды`, `секунд`), минуты
/// (`мин`, `минута`, `минуты`, `минут`), часы (`ч`, `час`, `часа`, `часов`),
/// дни (`д`, `день`, `дня`, `дней`) и устаревшая «ночь» (= 8 часов).
/// Возвращает `None` для пустой строки, мусора, отсутствия единицы,
/// неположительного/неконечного числа или неконечного результата.
#[must_use]
pub fn parse_duration_to_unit(duration: &str) -> Option<(f32, TimeUnit)> {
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
    let (value, time_unit) = match unit.as_str() {
        "сек" | "секунда" | "секунды" | "секунд" => {
            (amount, TimeUnit::Second)
        }
        "мин" | "минута" | "минуты" | "минут" => (amount, TimeUnit::Minute),
        "ч" | "час" | "часа" | "часов" => (amount, TimeUnit::Hour),
        "д" | "день" | "дня" | "дней" => (amount, TimeUnit::Day),
        "ночь" | "ночи" | "ночей" => (amount * 8.0, TimeUnit::Hour),
        _ => return None,
    };
    let hours = value * time_unit.hours_per_unit();
    (value.is_finite() && value > 0.0 && hours.is_finite() && hours > 0.0)
        .then_some((value, time_unit))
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
