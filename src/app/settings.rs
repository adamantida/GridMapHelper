//! Настройки приложения (`%APPDATA%/GridMapHelper/settings.json`): геометрия главного
//! окна и калькулятора, размеры модальных окон, шаблоны путей и качество AVIF.
//!
//! Загрузка устойчива к отсутствию и повреждению файла: в этом случае возвращаются
//! значения по умолчанию. Запись атомарная (временный файл → `rename`).

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::app::state::{PathTemplate, default_path_templates};
use crate::assets::{AVIF_QUALITY, AVIF_QUALITY_MAX, AVIF_QUALITY_MIN};
use crate::geometry::Rect;

use super::files::write_file_atomic;

/// Качество AVIF по умолчанию (совпадает с `assets::AVIF_QUALITY = 75.0`).
pub const DEFAULT_AVIF_QUALITY: u8 = AVIF_QUALITY as u8;
/// Минимальное допустимое качество AVIF.
pub const MIN_AVIF_QUALITY: u8 = AVIF_QUALITY_MIN as u8;
/// Максимальное допустимое качество AVIF.
pub const MAX_AVIF_QUALITY: u8 = AVIF_QUALITY_MAX as u8;
/// Количество встроенных шаблонов путей.
pub const PATH_TEMPLATE_COUNT: usize = 3;

/// Ширина главного окна по умолчанию (px).
pub const DEFAULT_WINDOW_WIDTH: f32 = 1440.0;
/// Высота главного окна по умолчанию (px).
pub const DEFAULT_WINDOW_HEIGHT: f32 = 900.0;
/// Минимальная ширина главного окна (px).
pub const MIN_WINDOW_WIDTH: f32 = 1100.0;
/// Минимальная высота главного окна (px).
pub const MIN_WINDOW_HEIGHT: f32 = 700.0;

/// Геометрия главного окна, сохраняемая между запусками.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowState {
    /// X-координата левого верхнего угла окна на экране (px).
    pub x: f32,
    /// Y-координата левого верхнего угла окна на экране (px).
    pub y: f32,
    /// Ширина окна (px).
    pub width: f32,
    /// Высота окна (px).
    pub height: f32,
    /// Окно развёрнуто на весь экран.
    #[serde(default)]
    pub maximized: bool,
}

impl WindowState {
    /// Размер и позиция главного окна по умолчанию.
    #[must_use]
    pub fn default_window() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: DEFAULT_WINDOW_WIDTH,
            height: DEFAULT_WINDOW_HEIGHT,
            maximized: false,
        }
    }
}

/// Позиция и размер плавающего окна (калькулятора маршрутов).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RectState {
    /// X-координата левого верхнего угла.
    pub x: f32,
    /// Y-координата левого верхнего угла.
    pub y: f32,
    /// Ширина.
    pub width: f32,
    /// Высота.
    pub height: f32,
}

/// Сохранённые размеры растягиваемых модальных окон `[ширина, высота]` в px.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SavedModalSizes {
    /// Окно «Сохранить атлас».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_dialog: Option<[f32; 2]>,
    /// Окно «Горячие клавиши».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcuts: Option<[f32; 2]>,
    /// Окно «О программе».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<[f32; 2]>,
    /// Окно «Настройки».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<[f32; 2]>,
    /// Окно «Экспорт PNG».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export: Option<[f32; 2]>,
    /// Окно восстановления несохранённых атласов.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore: Option<[f32; 2]>,
}

impl SavedModalSizes {
    /// Сбрасывает неконечные и неположительные размеры в `None`.
    pub fn sanitize(&mut self) {
        for size in [
            &mut self.save_dialog,
            &mut self.shortcuts,
            &mut self.about,
            &mut self.settings,
            &mut self.export,
            &mut self.restore,
        ] {
            if let Some([width, height]) = *size
                && (!width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0)
            {
                *size = None;
            }
        }
    }
}

/// Настройки приложения, сериализуемые в JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    /// Геометрия главного окна; `None` — размеры по умолчанию.
    pub window: Option<WindowState>,
    /// Геометрия калькулятора маршрутов; `None` — по умолчанию.
    pub calculator: Option<RectState>,
    /// Размеры растягиваемых модальных окон.
    pub modal_sizes: SavedModalSizes,
    /// Три шаблона путей.
    pub path_templates: [PathTemplate; 3],
    /// Индекс активного шаблона пути (0..=2).
    pub selected_path_template: usize,
    /// Качество AVIF для новых кодирований (1..=100).
    pub avif_quality: u8,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            window: None,
            calculator: None,
            modal_sizes: SavedModalSizes::default(),
            path_templates: default_path_templates(),
            selected_path_template: 0,
            avif_quality: DEFAULT_AVIF_QUALITY,
        }
    }
}

impl AppSettings {
    /// Приводит значения к допустимым диапазонам: качество AVIF `1..=100`,
    /// индекс шаблона `0..=2`, неконечные размеры окон отбрасываются.
    pub fn normalize(&mut self) {
        self.window = self
            .window
            .and_then(|window| sanitize_window_state(&window));
        self.calculator = self.calculator.and_then(|rect| sanitize_rect_state(&rect));
        self.modal_sizes.sanitize();
        self.selected_path_template = self.selected_path_template.min(PATH_TEMPLATE_COUNT - 1);
        self.avif_quality = self.avif_quality.clamp(MIN_AVIF_QUALITY, MAX_AVIF_QUALITY);
    }

    /// Качество AVIF в виде `f32` для `WorkerPool`/кодировщика (1.0..=100.0).
    #[must_use]
    pub fn avif_quality_f32(&self) -> f32 {
        f32::from(self.avif_quality.clamp(MIN_AVIF_QUALITY, MAX_AVIF_QUALITY))
    }

    /// Индекс активного шаблона пути, ограниченный числом шаблонов.
    #[must_use]
    pub fn selected_template_index(&self) -> usize {
        self.selected_path_template.min(PATH_TEMPLATE_COUNT - 1)
    }
}

/// Проверяет конечность и минимальные размеры геометрии окна; `None` — мусор.
#[must_use]
pub fn sanitize_window_state(state: &WindowState) -> Option<WindowState> {
    if !state.x.is_finite()
        || !state.y.is_finite()
        || !state.width.is_finite()
        || !state.height.is_finite()
    {
        return None;
    }
    if state.width <= 0.0 || state.height <= 0.0 {
        return None;
    }
    Some(WindowState {
        x: state.x,
        y: state.y,
        width: state.width.max(MIN_WINDOW_WIDTH),
        height: state.height.max(MIN_WINDOW_HEIGHT),
        maximized: state.maximized,
    })
}

/// Клампит геометрию окна к рабочей области одного экрана `screen_size`
/// (обёртка над [`clamp_window_state_with_monitors`]).
#[must_use]
pub fn clamp_window_state(state: &WindowState, screen_size: [f32; 2]) -> WindowState {
    let [width, height] = screen_size;
    if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
        return sanitize_window_state(state).unwrap_or_else(WindowState::default_window);
    }
    clamp_window_state_with_monitors(state, &[Rect::new(0.0, 0.0, width, height)])
}

/// Клампит геометрию окна к рабочим областям мониторов `monitors`.
///
/// - Если прямоугольник окна пересекает хотя бы одну рабочую область, позиция
///   `(x, y)` не меняется (окно на втором мониторе остаётся на месте); размер
///   ограничивается размерами этой рабочей области (с учётом минимального
///   1100×700, если область больше).
/// - Если окно не пересекает ни одну рабочую область, оно переносится в ближайшую
///   рабочую область и центрируется в ней.
/// - Флаг `maximized` сохраняется, а координаты обычного окна не теряются, чтобы
///   после восстановления из развёрнутого состояния окно вернулось на свой монитор.
/// - При пустом/некорректном списке мониторов возвращается только санитизированное
///   состояние (размер не меньше минимального).
#[must_use]
pub fn clamp_window_state_with_monitors(window: &WindowState, monitors: &[Rect]) -> WindowState {
    let safe = sanitize_window_state(window).unwrap_or_else(WindowState::default_window);
    let work_areas: Vec<Rect> = monitors
        .iter()
        .filter(|rect| {
            rect.x.is_finite()
                && rect.y.is_finite()
                && rect.width.is_finite()
                && rect.height.is_finite()
                && rect.width > 0.0
                && rect.height > 0.0
        })
        .copied()
        .collect();
    if work_areas.is_empty() {
        return safe;
    }
    let window_rect = Rect::new(safe.x, safe.y, safe.width, safe.height);
    let intersects = |work: &Rect| {
        window_rect.x < work.right()
            && window_rect.right() > work.x
            && window_rect.y < work.bottom()
            && window_rect.bottom() > work.y
    };
    let intersection_area = |work: &Rect| {
        let left = window_rect.x.max(work.x);
        let right = window_rect.right().min(work.right());
        let top = window_rect.y.max(work.y);
        let bottom = window_rect.bottom().min(work.bottom());
        (right - left).max(0.0) * (bottom - top).max(0.0)
    };
    if let Some(work) = work_areas
        .iter()
        .filter(|work| intersects(work))
        .max_by(|left, right| intersection_area(left).total_cmp(&intersection_area(right)))
    {
        let width = clamp_axis(safe.width, MIN_WINDOW_WIDTH, work.width);
        let height = clamp_axis(safe.height, MIN_WINDOW_HEIGHT, work.height);
        return WindowState {
            width,
            height,
            ..safe
        };
    }
    // Ближайшая рабочая область: минимальное расстояние между прямоугольниками.
    let distance = |work: &Rect| {
        let dx = if window_rect.right() < work.x {
            work.x - window_rect.right()
        } else if window_rect.x > work.right() {
            window_rect.x - work.right()
        } else {
            0.0
        };
        let dy = if window_rect.bottom() < work.y {
            work.y - window_rect.bottom()
        } else if window_rect.y > work.bottom() {
            window_rect.y - work.bottom()
        } else {
            0.0
        };
        dx * dx + dy * dy
    };
    let nearest = work_areas
        .iter()
        .min_by(|left, right| distance(left).total_cmp(&distance(right)))
        .copied()
        .unwrap_or(work_areas[0]);
    let width = clamp_axis(safe.width, MIN_WINDOW_WIDTH, nearest.width);
    let height = clamp_axis(safe.height, MIN_WINDOW_HEIGHT, nearest.height);
    WindowState {
        x: nearest.x + (nearest.width - width) * 0.5,
        y: nearest.y + (nearest.height - height) * 0.5,
        width,
        height,
        maximized: safe.maximized,
    }
}

/// Ограничивает размер окна: не меньше `min`, но не больше рабочей области `max`.
fn clamp_axis(value: f32, min: f32, max: f32) -> f32 {
    let max = max.max(1.0);
    let min = min.min(max);
    value.clamp(min, max)
}

/// Проверяет конечность и положительные размеры `RectState`; `None` — мусор.
#[must_use]
pub fn sanitize_rect_state(rect: &RectState) -> Option<RectState> {
    if !rect.x.is_finite()
        || !rect.y.is_finite()
        || !rect.width.is_finite()
        || !rect.height.is_finite()
        || rect.width <= 0.0
        || rect.height <= 0.0
    {
        return None;
    }
    Some(*rect)
}

/// Загружает настройки из `path`; при отсутствии или повреждении файла возвращает
/// значения по умолчанию (без записи на диск).
#[must_use]
pub fn load_settings(path: impl AsRef<Path>) -> AppSettings {
    let text = match std::fs::read_to_string(path.as_ref()) {
        Ok(text) => text,
        Err(_) => return AppSettings::default(),
    };
    match serde_json::from_str::<AppSettings>(&text) {
        Ok(mut settings) => {
            settings.normalize();
            settings
        }
        Err(_) => AppSettings::default(),
    }
}

/// Атомарно сохраняет настройки в `path` (временный файл → `rename`).
///
/// Создаёт родительские папки; перед записью значения нормализуются.
pub fn save_settings_atomic(path: impl AsRef<Path>, settings: &AppSettings) -> std::io::Result<()> {
    let mut normalized = settings.clone();
    normalized.normalize();
    let mut json = serde_json::to_string_pretty(&normalized)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    json.push('\n');
    write_file_atomic(path.as_ref(), json.as_bytes())
}
